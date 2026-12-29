import { createHash } from "node:crypto";
import { once } from "node:events";
import { lstatSync } from "node:fs";
import { createConnection } from "node:net";
import { dirname } from "node:path";
import type { ExtensionAPI } from "@oh-my-pi/pi-coding-agent";
import { eligible } from "./model";

type Row = Record<string, unknown>;

function record(value: unknown): Row {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error("Missing session record");
  return value as Row;
}

function blocks(value: unknown): Row[] {
  if (!Array.isArray(value)) throw new Error("Missing content blocks");
  return value.map(record);
}

function digest(value: unknown) {
  return typeof value === "string" && value.trim() ? createHash("sha256").update(value).digest("hex") : undefined;
}

function measurement(m: Row) {
  const { provider, model, upstreamProvider, upstreamModel, serviceTier, duration, ttft } = m;
  const u = m.usage == null ? undefined : record(m.usage);
  const cost = u?.cost == null ? undefined : record(u.cost);
  const usage = u && {
    input: u.input, output: u.output, cacheRead: u.cacheRead, cacheWrite: u.cacheWrite,
    totalTokens: u.totalTokens, tokensMissing: u.tokensMissing, aiuMissing: u.aiuMissing,
    cost: cost && { input: cost.input, output: cost.output, cacheRead: cost.cacheRead,
      cacheWrite: cost.cacheWrite, total: cost.total },
  };
  return { provider, model, upstreamProvider, upstreamModel, serviceTier, duration, ttft, usage };
}

function message(m: Row) {
  const { role, stopReason, toolName, toolCallId, isError } = m;
  if (role === "assistant") {
    const content = blocks(m.content).map(block => {
      const { type, name, id } = block;
      if (type !== "toolCall") return { type };
      const path = typeof name === "string" && ["read", "grep", "glob"].includes(name)
        ? record(block.arguments).path : undefined;
      return { type, name, id, arguments: { path: typeof path === "string" ? path : undefined } };
    });
    return { role, stopReason, content, ...measurement(m) };
  }
  if (role === "toolResult") {
    let bytes = 0, chars = 0;
    for (const block of blocks(m.content)) if (block.type === "text") {
      if (typeof block.text !== "string") throw new Error("Missing tool result text");
      bytes += Buffer.byteLength(block.text);
      for (const _ of block.text) chars++;
    }
    return { role, toolName, toolCallId, isError, size: { chars, bytes },
      details: toolName === "task" ? measurement(record(m.details ?? {})) : undefined };
  }
  if (role === "user" || m.attribution === "user") {
    const parts = Array.isArray(m.content) ? m.content : [m.content];
    const content = parts.map((part: unknown) => {
      if (typeof part === "string") return digest(part);
      const block = record(part);
      return block.type === "text" ? digest(block.text) : null;
    });
    const rich = role === "user" ? m.richText : record(m.details ?? {}).richText;
    const richText = rich == null ? undefined : Array.isArray(rich) ? rich.map((part: unknown) => {
      if (typeof part === "string") return digest(part);
      const block = record(part);
      return block.type === "md" ? { type: "md", data: digest(block.data) } : null;
    }) : false;
    return { role, customType: digest(m.customType) ?? "user", synthetic: m.synthetic, attribution: m.attribution,
      excludeFromContext: m.excludeFromContext, historyRewriteAt: m.historyRewriteAt != null || m.shakeRewriteAt != null ? true : undefined,
      content, richText, details: role !== "user" ? { richText } : undefined };
  }
  if (m.customType === "agora.personal" || m.customType === "agora.thread") throw new Error("Unmeasured inline briefing");
  return { role, customType: "ignored" };
}

export function counters(row: Row) {
  const { type, id, customType } = row;
  if (type === "message") return { type, id, message: message(record(row.message)) };
  if (type === "model_usage") return { type, id, ...measurement(row) };
  if (type === "custom_message") return { type, id, ...message(row) };
  if (type === "custom" && customType === "agora.brief") {
    const { customType, bytes, chars } = record(row.data);
    return { type, id, customType: "agora.brief", data: { customType, bytes, chars } };
  }
  if (type === "custom" && customType === "committed-head") {
    const blocks = record(row.data).systemPrompt;
    const hasVault = (Array.isArray(blocks) ? blocks : [blocks]).some((b: string) => b.includes("<kb-context "));
    return { type, id, customType, hasVault };
  }
  return { type, id };
}

export default function measure(pi: ExtensionAPI) {
  let original: string | undefined;
  let detached = false;
  const detach = () => { detached = true; };
  pi.on("session_start", (_, ctx) => { original ??= ctx.sessionManager.getSessionId(); });
  pi.on("session_branch", detach);
  pi.on("session_switch", detach);
  pi.on("session_clear", detach);
  pi.registerCommand("agora-measure", {
    description: "Send this idle ephemeral session's usage to the local field reviewer",
    async handler(args, ctx) {
      const sm = ctx.sessionManager;
      const h = sm.getHeader();
      if (!h || detached || !original || !ctx.hasUI || !ctx.isIdle() || ctx.hasPendingMessages() || sm.getSessionFile()
          || !eligible(ctx.mode, ctx.agent.kind, h.parentSession, sm.getSessionId(), original) || h.forkTrigger
          || ["forkBaseline", "branchOf", "inheritedThroughEntryId", "continuationOf", "forkedAt"].some(k => record(h)[k] != null)) {
        return ctx.ui.notify("Use the original idle --no-session terminal only.", "error");
      }
      try {
        await send(args.trim(), record(h), sm.getEntries());
        ctx.ui.notify("Counters sent. Check the owner terminal for acceptance.", "info");
      } catch {
        ctx.ui.notify("Measurement unconfirmed. Check the owner terminal.", "error");
      }
    },
  });
}

async function send(path: string, header: Row, entries: readonly unknown[]) {
  if (!/^\/tmp\/agora-field-[a-zA-Z0-9]{24}\/(baseline|trial)$/.test(path)) throw new Error("Invalid socket");
  const dir = lstatSync(dirname(path));
  if (!dir.isDirectory() || dir.uid !== process.getuid?.() || (dir.mode & 0o077) || !lstatSync(path).isSocket()) throw new Error("Not private");
  const socket = createConnection(path);
  socket.setTimeout(10000, () => socket.destroy(new Error("Timeout")));
  try {
    await once(socket, "connect");
    const { type, version, id, timestamp, cwd } = header;
    socket.write(JSON.stringify({ type, version, id, timestamp, cwd, entries: entries.length }) + "\n");
    for (const row of entries) if (!socket.write(JSON.stringify(counters(record(row))) + "\n")) await once(socket, "drain");
    const done = once(socket, "finish");
    socket.end();
    await done;
  } finally { socket.destroy(); }
}
