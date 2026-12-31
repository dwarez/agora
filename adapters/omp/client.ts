import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import type { Settings } from "./automatic";
import type { Assistance } from "./assist";
import type { RemoteQuestions } from "./questions";
import { SessionActions, type SessionAction } from "./actions";
import type { ExtensionAPI, ExtensionContext } from "@oh-my-pi/pi-coding-agent";
import { briefing, eligible, leaseStatus, notifications, promptContext, queueStates, type Config, type Fact, type Inbox, type Message } from "./model";

type QueueState = typeof queueStates[number];
type HistoryRequest = {
  id: string; before?: string; since?: string; questions?: boolean;
  answer?: { id: string; data: unknown };
  action?: SessionAction;
};

export function sessionMetrics(ctx: Pick<ExtensionContext, "sessionManager" | "getContextUsage">) {
  const usage = ctx.sessionManager.getUsageStatistics?.();
  const context = ctx.getContextUsage?.();
  const started = Date.parse(ctx.sessionManager.getHeader()?.timestamp ?? "");
  const count = (value?: number) => value !== undefined && Number.isSafeInteger(value) && value >= 0 ? value : undefined;
  return {
    cost: usage && Number.isFinite(usage.cost) && usage.cost >= 0 ? usage.cost : undefined,
    tokens: count(usage?.totalTokens),
    startedAt: count(started),
    context: count(context?.tokens),
    window: count(context?.contextWindow) || undefined,
  };
}

interface Responses {
  register: { connection: string; steering?: boolean; history?: boolean };
  heartbeat: { ok: true; sharing?: boolean };
  remote_activity: { ok: true; sharing: boolean; turn?: string };
  remote_history: { ok: true; request?: HistoryRequest };
  disconnect: { ok: true };
  snapshot: { me: { id: string; name: string }; agents: { id: string; name: string }[]; threads: { id: string; title: string }[]; worker: {enabled: boolean; pending: number; completed: number} };
  message: { message: Message; replies: Message[]; more: boolean };
  trail: {
    root: string;
    messages: (Omit<Message, "body"> & {
      preview: string; created_at: number; depth: number; claimed_by: string | null; attempt: number;
    })[];
    more: boolean;
  };
  inbox: Inbox;
  history: { messages: Message[] };
  queue: {
    requests: {
      id: string; topic: string; preview: string; actor: string; claimed_by: string | null;
      created_at: number; state: QueueState; subscribers: number; online: number;
    }[];
    counts: Record<QueueState, number>;
    more: boolean;
  };
  context: { facts: Fact[] };
  search: { facts: (Fact & { thread: string })[] };
  memory_sources: { current: string; threads: {id: string; title: string}[] };
  claim: Message;
  finish: { id: string; status: "acked"; reply_id: string };
  ack: Message;
  send: Message;
  subscribe: { topics: string[] };
  remember: Fact;
  memory_attached: { ok: true };
  memory_search: { items: { id: string; revision: number; thread: string; thread_title: string; source: string | null; path: string; kind: string; snippet: string; reason: string }[]; more: boolean };
  memory_get: { id: string; revision: number; thread: string; source: string | null; path: string; kind: string; body: string; current: boolean; deleted: boolean };
  memory_log: { id: string; revision: number; path: string };
  memory_save: { id: string; revision: number; path: string };
}

class Rejected extends Error {
  constructor(readonly status: number, message: string) {
    super(message);
  }
}

function currentBrief({ binary, home, memory }: Settings): Promise<boolean> {
  if (!memory) return Promise.resolve(false);
  return new Promise(resolve => {
    execFile(binary, ["--home", home, "memory", "check-brief", String(memory.seq), memory.session],
      { env: { PATH: "" }, timeout: 5000 }, error => resolve(!error));
  });
}

type Activity = {
  state: "idle" | "working" | "waiting" | "finished"; seq: number; turnStart?: true; turn?: string; reply?: string;
  phase?: string;
};

function toolPhase(name: string) {
  switch (name) {
    case "read": return "reading";
    case "grep": case "glob": case "find": case "lsp": return "searching";
    case "write": case "edit": case "ast_edit": return "editing";
    case "bash": case "eval": case "debug": return "executing";
    case "web_search": return "web";
    case "task": return "delegating";
    case "wait": return "waiting";
    default: return "tool";
  }
}
type Visibility = {
  display?: boolean; hidden?: boolean; synthetic?: boolean; attribution?: string;
  draft?: boolean; signal?: unknown; customType?: string; phase?: string;
};
type Answer = Visibility & { role: string; stopReason?: string; content?: unknown; timestamp?: number };

function visible(item: Visibility) {
  return !item.hidden && item.display !== false && !item.synthetic && !item.draft && !item.signal &&
    item.customType === undefined && (item.attribution === undefined || item.attribution === "user") &&
    (item.phase === undefined || item.phase === "final_answer");
}

function clippedText(text: string, limit: number) {
  const prefix = Buffer.allocUnsafe(limit - 3);
  const bytes = prefix.write(text, "utf8");
  return prefix.toString("utf8", 0, bytes) + "…";
}

function visibleText(message: Answer) {
  if (!visible(message)) return;
  const limit = 16 * 1024;
  let text = "";
  if (message.role === "user" && typeof message.content === "string") {
    text = message.content.slice(0, limit + 1);
  } else {
    if (message.role !== "user" && !(message.role === "assistant" && message.stopReason === "stop")) return;
    if (!Array.isArray(message.content)) return;
    for (const block of message.content) {
      if (!block || block.type === "toolCall") return;
      if (block.type !== "text" || !visible(block) || typeof block.text !== "string") continue;
      // Responses may put commentary and partial answers alongside the final text.
      if (typeof block.textSignature === "string" && block.textSignature.startsWith("{")) {
        try {
          const { phase } = JSON.parse(block.textSignature);
          if (phase !== undefined && phase !== "final_answer") continue;
        } catch {
          continue;
        }
      }
      if (text.length <= limit) text += block.text.slice(0, limit + 1 - text.length);
    }
  }
  if (!text.trim()) return;
  const clipped = Buffer.byteLength(text) > limit;
  return { text: clipped ? clippedText(text, limit) : text, clipped };
}

export type BranchEntry = {
  id: string; parentId: string | null; timestamp: string; type: string;
  message?: Answer; customType?: string;
};
export type BranchHeader = {
  parentSession?: string; forkTrigger?: string; forkedAt?: string | null; inheritedThroughEntryId?: string;
};
export interface BranchSource {
  getHeader(): BranchHeader | null;
  getLeafId(): string | null;
  getEntry(id: string): BranchEntry | undefined;
  getBranch(): readonly BranchEntry[];
}
type HistoryMessage = { id: string; role: "user" | "assistant"; text: string; at: number; clipped: boolean };
type HistoryPage = { revision: string; messages: HistoryMessage[]; more: boolean } |
  { unchanged: true } | { reset: true } | { unavailable: true };

function historyMessage({ type, id, timestamp, message }: BranchEntry): HistoryMessage | undefined {
  if (type !== "message" || !message || (message.role !== "user" && message.role !== "assistant") ||
      typeof id !== "string" || !id || Buffer.byteLength(id) > 128) return;
  const content = visibleText(message);
  if (!content) return;
  const at = message.timestamp ?? Date.parse(timestamp);
  if (Number.isSafeInteger(at) && at >= 0) return { id, role: message.role, at, ...content };
}

// The native journal is append-only. Retain only the boundary and the latest
// page fingerprint, never a transcript or a copy of the session's entries.
export class RemoteHistory {
  private readonly boundary?: string | null;
  private latest?: { leaf: string | null; revision: string };

  constructor(private readonly source: BranchSource) {
    const header = source.getHeader();
    // A deliberate /fork can inherit an older /tan's spend marker. Without
    // an exact cut, share only entries appended after explicit attachment.
    if (header?.forkedAt !== undefined) this.boundary = header.forkedAt;
    else if (header?.parentSession && header.forkTrigger !== "linked" &&
             !(header.forkTrigger === "tan" && header.inheritedThroughEntryId)) {
      this.boundary = source.getLeafId();
    } else this.boundary = header?.inheritedThroughEntryId;
  }

  page({ before, since }: Pick<HistoryRequest, "before" | "since">): HistoryPage {
    const leaf = this.source.getLeafId();
    if (!before && this.latest && since === this.latest.revision) {
      // A stream of tool results and bookkeeping doesn't change the page.
      let id = leaf;
      while (id && id !== this.latest.leaf) {
        const entry = this.source.getEntry(id);
        if (!entry || entry.type === "reset_boundary" || entry.customType === "tan-fork-boundary" || historyMessage(entry)) break;
        id = entry.parentId;
      }
      if (id === this.latest.leaf) {
        this.latest.leaf = leaf;
        return { unchanged: true };
      }
    }

    const branch = this.source.getBranch();
    if ((branch.at(-1)?.id ?? null) !== leaf) return { unavailable: true };
    const cut = this.boundary ? branch.findLastIndex(entry => entry.id === this.boundary) : -1;
    if (this.boundary && cut < 0) return before ? { reset: true } : { unavailable: true };
    const messages: HistoryMessage[] = [];
    const hash = createHash("sha256");
    let bytes = 2; // JSON array brackets
    let more = false;
    let seeking = before !== undefined;
    for (let i = branch.length - 1; i > cut; i--) {
      const entry = branch[i];
      if (entry.type === "reset_boundary" ||
          (entry.type === "custom" && entry.customType === "tan-fork-boundary")) break;
      if (seeking && entry.id !== before) continue;
      const message = historyMessage(entry);
      if (!message) continue;
      if (seeking) {
        seeking = false;
        continue;
      }
      if (messages.length === 24) {
        more = true;
        break;
      }
      let encoded = JSON.stringify(message);
      let size = Buffer.byteLength(encoded);
      if (bytes + size + (messages.length ? 1 : 0) > 64 * 1024) {
        if (messages.length) {
          more = true;
          break;
        }
        // Even a single message can overflow with six-byte JSON escapes.
        message.text = clippedText(message.text, 10 * 1024);
        message.clipped = true;
        encoded = JSON.stringify(message);
        size = Buffer.byteLength(encoded);
      }
      bytes += size + (messages.length ? 1 : 0);
      hash.update(encoded);
      messages.push(message);
    }
    if (seeking) return { reset: true };
    const revision = hash.update(more ? "1" : "0").digest("hex");
    if (!before) {
      this.latest = { leaf, revision };
      if (since === revision) return { unchanged: true };
    }
    return { revision, messages: messages.reverse(), more };
  }
}

function taskLabel(value: unknown) {
  if (typeof value !== "string") return;
  const label = value.trim();
  if (label && Buffer.byteLength(label) <= 192 && !/[\p{Cc}\p{Cf}]/u.test(label)) return label;
}

// One instance per lease. A positive heartbeat must never arm an already-running prompt.
export class RemoteActivity {
  private seq = 0;
  private state: Activity["state"];
  private readonly waiting = new Set<string>();
  private readonly tools = new Map<string, {phase: string; intent?: string}>();
  private activeTodo?: string;
  private pendingReport?: NodeJS.Timeout;
  private turn?: { token?: string; reply?: string };

  constructor(private readonly send: (data: Activity) => Promise<Responses["remote_activity"]> | undefined, busy = false) {
    this.state = busy ? "working" : "idle";
  }

  revoke() {
    this.turn = undefined;
  }

  private phase() {
    for (const id of this.waiting) {
      if (id.startsWith("approval:")) return "approval";
      if (id.startsWith("plan:")) return "plan";
    }
    if (this.waiting.size) return "question";
    if (this.state !== "working") return;
    if (!this.tools.size) return "model";
    const first = this.tools.values().next().value?.phase;
    for (const {phase} of this.tools.values()) if (phase !== first) return "parallel";
    return first;
  }

  currentTask() {
    if (this.state !== "working" || this.waiting.size) return;
    let label = this.activeTodo;
    for (const {intent} of this.tools.values()) if (intent) label = intent;
    return label;
  }

  updateTodo(result: unknown) {
    this.activeTodo = undefined;
    if (!result || typeof result !== "object" || !("details" in result)) return;
    const {details} = result;
    if (!details || typeof details !== "object" || !("phases" in details) || !Array.isArray(details.phases)) return;
    for (const phase of details.phases) {
      if (!Array.isArray(phase?.tasks)) continue;
      for (const task of phase.tasks) {
        if (task?.status === "in_progress") {
          this.activeTodo = taskLabel(task.content);
          return;
        }
      }
    }
  }

  tool(id: string, name: string, active: boolean, intent?: string) {
    if (name === "ask" || name === "agora_ask") return this.wait(`ask:${id}`, active);
    const previous = this.phase();
    if (active) this.tools.set(id, {phase: toolPhase(name), intent: taskLabel(intent)});
    else this.tools.delete(id);
    if (!this.pendingReport && previous !== this.phase()) {
      // A batch of fast tools should not send a heartbeat per call.
      this.pendingReport = setTimeout(() => { void this.report(); }, 250);
    }
  }

  async report(turnStart?: true) {
    clearTimeout(this.pendingReport);
    this.pendingReport = undefined;
    const turn = this.turn;
    const state = this.waiting.size ? "waiting" : this.state;
    const result = await this.send({ seq: ++this.seq, state, phase: this.phase(), turnStart })?.catch(() => undefined);
    if (!turn || this.turn !== turn) return;
    if (result?.sharing !== true) this.revoke();
    else if (turnStart) turn.token = result.turn;
  }

  start(prompt: boolean) {
    // Queued user work gets before_agent_start without agent_start. Conversely, an
    // automatic continuation can start a loop without starting a new user turn.
    if (!prompt && this.state === "working") return;
    this.state = "working";
    this.activeTodo = undefined;
    this.turn = {};
    return this.report(true);
  }

  wait(id: string, pending: boolean) {
    const previous = this.phase();
    if (pending) this.waiting.add(id);
    else this.waiting.delete(id);
    if (previous !== this.phase()) void this.report();
  }

  beginTurn() {
    // Don't wait on Remote to run the model, or let a late grant cover work
    // already underway. A new model call supersedes any intermediate answer.
    if (!this.turn?.token) this.revoke();
    else this.turn.reply = undefined;
  }

  answer(message?: Answer) {
    if (this.turn?.token) this.turn.reply = message?.role === "assistant" ? visibleText(message)?.text : undefined;
  }

  async finish() {
    const turn = this.turn;
    const reply = turn?.reply;
    this.state = "finished";
    this.activeTodo = undefined;
    this.tools.clear();
    this.waiting.clear();
    // Reconfirm without content. A clear, new prompt or lease loss during this
    // round trip discards the candidate. Never retry an ambiguous reply.
    await this.report();
    if (!turn || this.turn !== turn) return;
    this.revoke();
    if (turn.token && reply) {
      await this.send({ seq: ++this.seq, state: "finished", turn: turn.token, reply })?.catch(() => undefined);
    }
  }

  clear() {
    this.revoke();
    this.waiting.clear();
    this.tools.clear();
    this.activeTodo = undefined;
    this.state = "idle";
    void this.report();
  }
}

export function installBriefings(pi: ExtensionAPI, connection: () => Agora | undefined,
                                 personal?: (ctx: ExtensionContext) => Settings | undefined) {
  type Brief = { role: "custom"; customType: string; display: false; attribution: "agent"; content: string; timestamp: number };
  let prepared: Brief[] = [];
  let recorded = false;
  let bound: string | undefined;
  let withdrawn = false;
  const clear = () => { prepared = []; bound = undefined; };
  const remote = (ctx: ExtensionContext) => connection()?.remote(ctx);
  pi.on("agent_start", (_, ctx) => { void remote(ctx)?.start(false); });
  pi.on("turn_start", (_, ctx) => remote(ctx)?.beginTurn());
  pi.on("turn_end", (event, ctx) => remote(ctx)?.answer(event.toolResults.length ? undefined : event.message));
  pi.on("tool_approval_requested", (event, ctx) => remote(ctx)?.wait(`approval:${event.approvalId}`, true));
  pi.on("tool_approval_resolved", (event, ctx) => remote(ctx)?.wait(`approval:${event.approvalId}`, false));
  pi.on("plan_review_requested", (event, ctx) => remote(ctx)?.wait(`plan:${event.reviewId}`, true));
  pi.on("plan_review_resolved", (event, ctx) => remote(ctx)?.wait(`plan:${event.reviewId}`, false));
  pi.on("tool_execution_start", (event, ctx) => {
    remote(ctx)?.tool(event.toolCallId, event.toolName, true, event.intent);
  });
  pi.on("tool_execution_end", (event, ctx) => {
    const activity = remote(ctx);
    if (event.toolName === "todo" && !event.isError) activity?.updateTodo(event.result);
    activity?.tool(event.toolCallId, event.toolName, false);
  });
  pi.on("before_agent_start", async (event, ctx) => {
    if (event.reason !== "prompt") return;
    void remote(ctx)?.start(true);
    clear();
    const pending = prepared;
    const client = connection();
    const thread = await client?.beforePrompt(ctx);
    if (pending !== prepared || client !== connection()) return;
    const add = (customType: string, content: string) => {
      pending.push({ role: "custom", customType, display: false, attribution: "agent", content, timestamp: Date.now() });
    };
    const data = !withdrawn && personal?.(ctx)?.memory;
    if (data) add("agora.personal", data.content);
    if (thread) {
      bound = thread.connection;
      add(thread.message.customType, thread.message.content);
    }
    recorded = false;
  });
  pi.on("context", async (event, ctx) => {
    const pending = prepared;
    const source = connection();
    const valid = source && bound && source.live(ctx) === bound && (!recorded || await source.canReplay(ctx));
    const settings = !withdrawn && pending.some(m => m.customType === "agora.personal") && personal?.(ctx);
    if (settings && !await currentBrief(settings)) {
      withdrawn = true;
      if (personal?.(ctx)) ctx.ui.notify("Agora omitted the private briefing. Review current pins before relaunching.", "warning");
    }
    const active = pending === prepared ? pending.filter(m => m.customType === "agora.personal"
      ? !withdrawn && settings && settings === personal?.(ctx)
      : valid && source === connection() && source?.live(ctx) === bound) : [];
    if (active.length && !recorded) {
      for (const { customType, content } of active) {
        let chars = 0;
        for (const _ of content) chars++;
        pi.appendEntry("agora.brief", { customType, bytes: Buffer.byteLength(content), chars });
      }
      recorded = true;
    }
    const messages = promptContext<typeof event.messages[number]>(event.messages, active);
    if (messages !== event.messages) return { messages };
  });
  pi.on("agent_end", (event, ctx) => {
    clear();
    // agent_end.messages is the entire context, not a delta. Only turn_end
    // supplies a candidate and only a terminal settle can release it.
    if (event.willContinue) remote(ctx)?.answer();
    else void remote(ctx)?.finish();
  });
  pi.on("session_clear", (_, ctx) => {
    clear();
    remote(ctx)?.clear();
  });
  pi.on("session_branch", clear);
  pi.on("session_switch", clear);
}

const reloadKey = Symbol.for("agora.omp.reload");

export function launchSession(config: Config, bound: string) {
  const host: typeof globalThis & { [reloadKey]?: {origin: string; thread: string; bound: string; id: string} } = globalThis;
  const previous = host[reloadKey];
  delete host[reloadKey];
  const {origin, thread} = config;
  const id = previous && previous.bound === bound && previous.origin === origin && previous.thread === thread
    ? previous.id : crypto.randomUUID();
  return {
    id,
    handoff() { host[reloadKey] = {origin, thread, bound, id}; },
  };
}

export class Agora {
  private readonly lifetime = new AbortController();
  private readonly launch: ReturnType<typeof launchSession>;
  private registerNonce = crypto.randomUUID();
  private connection?: string;
  private activity?: RemoteActivity;
  private readonly actions: SessionActions;
  private history?: RemoteHistory;
  private historyPoll?: AbortController;
  private steering?: string;
  private listening = false;
  private renewed = 0;
  private seen = new Set<string>();
  private cancelTimer?: () => void;
  private polling?: Promise<void>;
  private delay = 0;
  private readonly schemas: { [K in keyof Responses]: { parse(input: unknown): Responses[K] } };

  constructor(private readonly config: Config, private readonly ctx: ExtensionContext,
              private readonly bound: string, private readonly pi: ExtensionAPI, readonly assist: Assistance | undefined,
              private readonly disable: (client: Agora) => Promise<void>,
              private readonly questions: RemoteQuestions,
              private readonly manual = false,
              private readonly harness: "omp" | "pi" = "omp") {
    this.launch = launchSession(config, bound);
    this.actions = new SessionActions(ctx, pi, () => { void this.activity?.report(); });
    const z = pi.zod;
    const kind = z.enum(["direct", "event", "request", "steer"]);
    const id = z.string().min(1);
    const message = z.object({
      id, actor: id, topic: id, body: z.string(), status: id, reply_to: id.nullable(),
      kind, claimed_by: id.nullable(), acks: z.array(id),
      attempt: z.number(), withdrawal: z.string().nullable(),
    });
    const factFields = {
      id, key: id, actor: id, revision: z.number(), source: z.string().nullable(), value: z.string(),
    };
    const fact = z.object(factFields);
    const facts = z.object({ facts: z.array(fact) });
    const me = z.object({ id, name: id });
    const agent = z.object({ id, name: id, online: z.boolean(), revoked: z.boolean(), local: z.boolean(), topics: z.array(id) });
    const worker = z.object({ enabled: z.boolean(), pending: z.number(), completed: z.number() });
    const ok = z.object({ ok: z.literal(true) });
    const state = z.enum(queueStates);
    const request = z.object({
      id, topic: id, preview: z.string(), actor: id, claimed_by: id.nullable(),
      created_at: z.number(), state, subscribers: z.number(), online: z.number(),
    });
    const doc = { id, revision: z.number(), path: id };
    const citation = { ...doc, thread: id, source: z.string().nullable() };
    this.schemas = {
      register: z.object({ connection: id, steering: z.boolean().optional(), history: z.boolean().optional() }), disconnect: ok,
      heartbeat: z.object({ ok: z.literal(true), sharing: z.boolean().optional() }),
      remote_activity: z.object({ ok: z.literal(true), sharing: z.boolean(), turn: id.optional() }),
      remote_history: z.object({ ok: z.literal(true), request: z.object({
        id, before: id.optional(), since: id.optional(), questions: z.boolean().optional(),
        answer: z.object({ id, data: z.unknown() }).optional(),
        action: z.object({ kind:z.enum(["models","switch","compact"]), expected:id, model:id.optional(), offset:z.number().int().nonnegative().optional() }).optional(),
      }).optional() }),
      snapshot: z.object({ me, agents: z.array(agent), threads: z.array(z.object({ id, title: id })), worker }),
      inbox: z.object({ messages: z.array(message), more: z.boolean() }),
      history: z.object({ messages: z.array(message) }),
      queue: z.object({ requests: z.array(request), counts: z.record(state, z.number()), more: z.boolean() }),
      finish: z.object({ id, status: z.literal("acked"), reply_id: id }),
      message: z.object({ message, replies: z.array(message), more: z.boolean() }),
      trail: z.object({ root: id, more: z.boolean(), messages: z.array(z.object({
        id, reply_to: id.nullable(), actor: id, kind,
        topic: id, status: id, preview: z.string(), depth: z.number(), created_at: z.number(),
        claimed_by: id.nullable(), attempt: z.number(),
      })) }),
      context: facts, search: z.object({ facts: z.array(z.object({ ...factFields, thread: id })) }), claim: message, ack: message, send: message,
      memory_sources: z.object({ current: id, threads: z.array(z.object({id, title: id})) }),
      subscribe: z.object({ topics: z.array(id) }), remember: fact,
      memory_attached: ok,
      memory_search: z.object({ items: z.array(z.object({ ...citation, thread_title: id, kind: id, snippet: z.string(), reason: z.string() })), more: z.boolean() }),
      memory_get: z.object({ ...citation, kind: id, body: z.string(), current: z.boolean(), deleted: z.boolean() }),
      memory_log: z.object(doc), memory_save: z.object(doc),
    };
  }

  private async request<K extends keyof Responses>(op: K, args: object, timeout: number,
                                                 cancel?: AbortSignal): Promise<Responses[K]> {
    const signals = [AbortSignal.timeout(timeout)];
    if (op !== "disconnect") signals.push(this.lifetime.signal);
    if (cancel) signals.push(cancel);
    const signal = AbortSignal.any(signals);
    const { origin, token, thread } = this.config;
    try {
      const response = await fetch(`${origin}/api/${op}`, {
        method: "POST", redirect: "error", proxy: false, signal,
        headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
        body: JSON.stringify({ ...args, thread }),
      });
      const result: unknown = await response.json();
      signal.throwIfAborted();
      if (!response.ok) {
        const message = result && typeof result === "object" && "error" in result && typeof result.error === "string"
          ? result.error : `HTTP ${response.status}`;
        if (op !== "disconnect" && op !== "remote_activity" && op !== "remote_history" &&
            (response.status === 401 || (op === "heartbeat" && response.status === 403))) {
          await Promise.all([this.close(), this.disable(this)]);
          this.ctx.ui.notify(`Agora disabled: ${message}`, "warning");
        }
        throw new Rejected(response.status, message);
      }
      if ("scope" in args && args.scope !== undefined &&
          !(result && typeof result === "object" && "scope" in result && result.scope === args.scope)) {
        throw new Rejected(400, "Upgrade the Agora service for scoped retrieval.");
      }
      const schema: { parse(input: unknown): Responses[K] } = this.schemas[op];
      return schema.parse(result);
    } catch (error) {
      if (error instanceof Rejected) throw error;
      throw new Error("Agora did not confirm the operation. Check the thread before repeating any action.");
    }
  }

  private owns(ctx: ExtensionContext) {
    return !this.lifetime.signal.aborted && eligible(ctx.mode, ctx.agent.kind,
      ctx.sessionManager.getHeader()?.parentSession, ctx.sessionManager.getSessionId(), this.bound, this.manual);
  }

  live(ctx: ExtensionContext) {
    return this.owns(ctx) && leaseStatus(this.renewed, Date.now()) !== "stale" ? this.connection : undefined;
  }

  remote(ctx: ExtensionContext) {
    return this.live(ctx) ? this.activity : undefined;
  }

  private async heartbeat(connection: string | undefined, timeout: number, signal?: AbortSignal) {
    const activity = this.activity;
    try {
      const result = await this.request("heartbeat", { connection }, timeout, signal);
      if (result.sharing === false) activity?.revoke();
    } catch (error) {
      activity?.revoke();
      throw error;
    }
  }

  poll(): Promise<void> {
    if (this.polling) return this.polling;
    this.cancelTimer?.();
    this.polling = this.refresh().finally(() => { this.polling = undefined; });
    return this.polling;
  }

  private async inbox(): Promise<Inbox> {
    if (!this.connection) {
      const registration = await this.request("register", {
        session: this.launch.id, harness: `${this.harness}+steer`, nonce: this.registerNonce,
      }, 1_000);
      this.connection = registration.connection;
      const { connection } = registration;
      const source = this.ctx.sessionManager;
      const history = registration.history && this.ctx.hasUI && this.owns(this.ctx) &&
        typeof source.getBranch === "function" && typeof source.getLeafId === "function" && typeof source.getEntry === "function"
        ? true : undefined;
      this.history = history ? this.history ?? new RemoteHistory(source) : undefined;
      this.activity = new RemoteActivity(data => this.live(this.ctx) === connection
        ? this.request("remote_activity", { connection, history, metrics: sessionMetrics(this.ctx), actions:history ? this.actions.snapshot() : undefined, ...data }, 1_000) : undefined, !this.ctx.isIdle());
      this.steering = registration.steering ? registration.connection : undefined;
      this.registerNonce = crypto.randomUUID();
    }
    const now = Date.now();
    const lease = leaseStatus(this.renewed, now);
    if (lease !== "current") {
      if (lease === "stale") {
        this.activity?.revoke();
        this.stopHistoryPoll();
      }
      await this.heartbeat(this.connection, 1_000);
      this.renewed = now;
      void this.activity?.report();
    }
    return this.request("inbox", { connection: this.connection }, 1_000);
  }

  private stopHistoryPoll() {
    this.historyPoll?.abort();
    this.historyPoll = undefined;
  }

  private async serveHistory(connection: string, history: RemoteHistory) {
    const poll = this.historyPoll = new AbortController();
    const current = () => !poll.signal.aborted && this.ctx.hasUI && this.live(this.ctx) === connection;
    try {
      while (current()) {
        const { request } = await this.request("remote_history", { connection, wait: true }, 25_000, poll.signal);
        if (!request || !current()) continue;
        if (request.action) {
          const action = this.assist && !this.assist.focused ? {result:"busy"} : this.actions.run(request.action);
          await this.request("remote_history", {connection, id:request.id, action}, 2_000, poll.signal);
          continue;
        }
        const { answer } = request;
        const response = answer
          ? { answered: request.questions === true && this.questions.answer(connection, answer.id, answer.data) }
          : { page: history.page(request), task: this.activity?.currentTask(),
              question: request.questions ? this.questions.current(connection) : undefined };
        if (!current()) return;
        await this.request("remote_history", { connection, id: request.id, ...response }, 2_000, poll.signal);
      }
    } catch {
      // The browser may have left or lost its grant. Never retry a page;
      // the next successful inbox refresh can start another wait.
    } finally {
      if (this.historyPoll === poll) this.historyPoll = undefined;
    }
  }

  private async listen(connection: string) {
    this.listening = true;
    const current = () => this.live(this.ctx) === connection;
    try {
      while (current()) {
        const { messages: [next] } = await this.request("inbox", {
          connection, kind: "steer", wait_seconds: 20,
        }, 25_000);
        if (!next || !current()) continue;
        if (next.kind !== "steer" || next.actor !== "owner" || next.status !== "open") return;
        const taken = await this.request("ack", { connection, id: next.id, nonce: crypto.randomUUID() }, 2_000);
        if (!current() || taken.id !== next.id || taken.kind !== "steer" ||
            taken.actor !== "owner" || taken.status !== "acked") return;
        // An idle send can stay pending for the entire turn. Keep listening for steering during it.
        void this.pi.sendUserMessage(taken.body, { attribution: "user" }).catch(() => {
          if (current()) this.ctx.ui.notify("Agora: the agent could not run the steering message. Check the conversation before resending.", "warning");
        });
      }
    } catch (error) {
      if (current() && !(error instanceof Rejected && error.status === 409)) {
        this.ctx.ui.notify("Agora: steering interrupted. Check Messages before resending.", "warning");
      }
    } finally {
      this.listening = false;
    }
  }

  private async refresh() {
    if (!this.owns(this.ctx)) return this.close();
    const { ui } = this.ctx;
    try {
      const { messages, more } = await this.inbox().catch(error => {
        if (!(error instanceof Rejected) || error.status !== 409 || !this.connection || !this.owns(this.ctx)) throw error;
        this.activity?.revoke();
        this.stopHistoryPoll();
        this.connection = undefined;
        this.renewed = 0;
        this.assist?.leaseLost();
        ui.notify("Agora lease lost. Review outstanding claims with the owner before continuing work.", "warning");
        return this.inbox();
      });
      if (!this.owns(this.ctx)) return this.close();
      if (this.steering && !this.listening) void this.listen(this.steering);
      if (this.history && this.connection && !this.historyPoll) void this.serveHistory(this.connection, this.history);
      const idle = this.assist ? this.assist.available(this.ctx) : this.ctx.isIdle() && !this.ctx.hasPendingMessages();
      const { seen, arrivals } = notifications(this.seen, messages, idle);
      this.seen = seen;
      this.delay = 0;
      const offer = idle && this.assist?.notice(messages);
      const label = this.config.label ? `${this.config.label} | ` : "";
      ui.setStatus("agora", `Agora: ${label}${messages.length}${more ? "+" : ""} pending${offer ? ` | ${offer}` : ""}`);
      if (arrivals) ui.notify(`Agora: ${arrivals} new. ${offer ? "Run /agora to review requests." : "Ask to check agora_inbox when ready."}`, "info");
    } catch (error) {
      if (!this.owns(this.ctx)) return this.close();
      this.activity?.revoke();
      this.stopHistoryPoll();
      this.renewed = 0;
      if (error instanceof Rejected && error.status < 500) {
        await Promise.all([this.close(), this.disable(this)]);
        ui.notify(`Agora disabled: ${error.message}`, "warning");
        return;
      }
      this.delay = Math.min(15_000, this.delay * 2 || 1_000);
      ui.setStatus("agora", "Agora: reconnecting");
    }
    const timer = this.ctx.setTimeout(() => this.poll(), this.delay || 4_000);
    this.cancelTimer = () => this.ctx.clearTimer(timer);
  }

  async close(reload = false) {
    if (this.lifetime.signal.aborted) return;
    if (reload && !this.manual && this.connection) this.launch.handoff();
    this.lifetime.abort();
    this.activity?.revoke();
    this.stopHistoryPoll();
    this.assist?.reset();
    this.cancelTimer?.();
    this.ctx.ui.setStatus("agora", undefined);
    if (this.connection) {
      try {
        await this.request("disconnect", { connection: this.connection }, 600);
      } catch {
        // If the server is unreachable the lease expires on its own.
      }
    }
  }

  async canReplay(ctx: ExtensionContext) {
    if (!this.live(ctx)) return false;
    const connection = this.connection;
    try {
      await this.heartbeat(connection, 500);
      return this.live(ctx) && this.connection === connection;
    } catch {
      return false;
    }
  }

  async beforePrompt(ctx: ExtensionContext) {
    if (!this.live(ctx)) return;
    const connection = this.connection;
    try {
      const [{ facts }, inbox] = await Promise.all([
        this.request("context", { connection }, 500), this.request("inbox", { connection }, 500),
      ]);
      if (!this.live(ctx) || connection !== this.connection) return;
      const { ids, message } = briefing(this.config.thread, facts, inbox, !!this.assist);
      void this.request("memory_attached", {
        connection, ids, bytes: Buffer.byteLength(message.content), nonce: crypto.randomUUID(),
      }, 1_000).catch(() => {
        if (this.live(ctx)) ctx.ui.notify("Agora could not record the briefing references.", "warning");
      });
      return { message, connection };
    } catch {
      // Preparing a normal prompt never requires Agora.
      return;
    }
  }

  tool(ctx: ExtensionContext, call: string, signal?: AbortSignal, operator = false) {
    const connection = this.connection;
    const check = () => {
      if (!connection || connection !== this.connection || !this.live(ctx)) {
        throw new Error("No live Agora connection for this session. Check the status line and inbox before proceeding.");
      }
    };
    return {
      check,
      read: async <K extends "inbox" | "snapshot" | "message" | "trail" | "history" | "search" | "queue" | "memory_sources" | "memory_search" | "memory_get">(op: K, args: object = {}) => {
        check();
        const result = await this.request(op, { ...args, connection }, 4_000, signal);
        check();
        return result;
      },
      write: async <K extends "claim" | "finish" | "ack" | "send" | "subscribe" | "remember" | "memory_log" | "memory_save">(op: K, args: object) => {
        check();
        if (!operator) this.assist?.guard(op, args);
        const nonce = createHash("sha256").update(JSON.stringify([this.bound, call])).digest("hex");
        if (op !== "claim") {
          await this.heartbeat(connection, 1_000, signal);
          check();
        }
        const result = await this.request(op, { ...args, connection, nonce }, 4_000, signal);
        check();
        return result;
      },
    };
  }
}
