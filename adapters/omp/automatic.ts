import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import type { ExtensionAPI, ExtensionContext } from "@oh-my-pi/pi-coding-agent";
import { Agora, installBriefings } from "./client";
import { RemoteQuestions } from "./questions";
import { Assistance } from "./assist";
import { configuration, eligible } from "./model";

export type Settings = {
  binary: string; home: string; url: string; name?: string; topics?: string[];
  harness?: "omp" | "pi";
  memory?: { seq: number; session: string; content: string };
};
type Directory = { threads: {id: string; title: string}[]; project: string };
type State = { name: string; private: true } | { name: string; title: string; thread: string; token: string } | { unchanged: true };

function connect(settings: Settings, cwd: string) {
  const child = spawn(settings.binary, ["--home", settings.home, "--url", settings.url, "omp-bridge"], {
    cwd, stdio: ["pipe", "pipe", "ignore"], env: { PATH: "" },
  });
  const reader = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const close = () => child.stdin.end();
  child.on("error", close);
  child.stdin.on("error", () => child.kill());
  return {
    close,
    async request<T>(args: object): Promise<T> {
      if (!child.stdin.writable) throw new Error("Agora connection closed. Restart the session.");
      child.stdin.write(JSON.stringify(args) + "\n");
      const line = await reader.next();
      if (line.done) throw new Error("Agora unavailable. Check the installed binary and workspace.");
      const response = JSON.parse(line.value);
      if (response.error) throw new Error(response.error);
      return response;
    },
  };
}

function label(text: string) {
  return text.replace(/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g, " ");
}

export function installAutomatic(pi: ExtensionAPI, settings: Settings, mount: (client: Pick<Agora, "tool" | "assist">) => void) {
  pi.registerFlag("no-agora", { type: "boolean", description: "Skip automatic Agora connection" });
  let bridge: ReturnType<typeof connect> | undefined;
  let client: Agora | undefined;
  const questions = new RemoteQuestions();
  let mounted = false;
  let suspended: string[] = [];
  let busy = false;
  let focused = true;
  let session: string | undefined;
  let lifetime = new AbortController();
  let started = false;
  let manual = false;
  const owns = (ctx: ExtensionContext) => !lifetime.signal.aborted && ctx.hasUI &&
    eligible(ctx.mode, ctx.agent.kind, ctx.sessionManager.getHeader()?.parentSession, ctx.sessionManager.getSessionId(), session, manual);

  function current() {
    if (!client) throw new Error("This session is private. The operator can link a thread with /agora.");
    return client;
  }

  async function hideTools() {
    if (!mounted || suspended.length) return;
    const active = pi.getActiveTools();
    suspended = active.filter(name => name.startsWith("agora_"));
    if (suspended.length) await pi.setActiveTools(active.filter(name => !suspended.includes(name)));
  }

  async function apply(state: State, ctx: ExtensionContext) {
    if (!owns(ctx)) return;
    if ("unchanged" in state) return client?.poll();
    const old = client;
    client = undefined;
    await old?.close();
    if (!owns(ctx)) return;
    if ("private" in state) {
      await hideTools();
      ctx.ui.setStatus("agora", `Agora: private (${state.name}) | /agora to link`);
      return;
    }
    const config = configuration({ AGORA_THREAD: state.thread, AGORA_TOKEN: state.token, AGORA_URL: settings.url });
    if (!config || !session) throw new Error("Invalid project enrollment");
    const assist = new Assistance();
    assist.focused = focused;
    client = new Agora({ ...config, label: `${label(state.title)} / ${label(state.name)}` }, ctx, session, pi, assist, async disabled => {
      if (client !== disabled) return;
      client = undefined;
      bridge?.close();
      bridge = undefined;
      await hideTools();
    }, questions, manual, settings.harness);
    if (!mounted) {
      questions.install(pi, ctx => client?.live(ctx), settings.harness);
      mount({ get assist() { return current().assist; }, tool: (...args) => current().tool(...args) });
      mounted = true;
    } else if (suspended.length) {
      await pi.setActiveTools([...pi.getActiveTools(), ...suspended]);
      suspended = [];
    }
    await client.poll();
  }

  async function close(reload = false) {
    lifetime.abort();
    session = undefined;
    const active = client;
    client = undefined;
    bridge?.close();
    bridge = undefined;
    await active?.close(reload);
  }

  function warn(ctx: ExtensionContext, error: unknown) {
    if (owns(ctx)) ctx.ui.notify(`Agora: ${error instanceof Error ? error.message : "connection failed"}`, "warning");
  }

  installBriefings(pi, () => client, ctx => session && !manual && owns(ctx) ? settings : undefined);

  async function start(ctx: ExtensionContext) {
    bridge ??= connect(settings, ctx.cwd);
    const state = await bridge.request<State>({ op: "start", harness: settings.harness, name: settings.name, topics: settings.topics });
    await apply(state, ctx);
  }

  pi.on("session_start", async (_, ctx) => {
    if (started || pi.getFlag("no-agora") || !owns(ctx)) return;
    started = true;
    session = ctx.sessionManager.getSessionId();
    busy = true;
    try {
      await start(ctx);
    } catch (error) {
      bridge?.close();
      bridge = undefined;
      warn(ctx, error);
    } finally { busy = false; }
  });

  pi.registerCommand("agora", {
    description: "Attach for this conversation, link a project, review work, reconnect or stop Agora",
    async handler(args, ctx) {
      const action = args.trim() || (!session ? "attach" : "");
      const id = ctx.sessionManager.getSessionId();
      const idle = () => focused && ctx.isIdle() && !ctx.hasPendingMessages() && !ctx.ui.getEditorText();
      if (!ctx.hasUI || !eligible(ctx.mode, ctx.agent.kind, ctx.sessionManager.getHeader()?.parentSession, id, id, true)) return;
      if (busy || !idle()) return ctx.ui.notify("Use /agora in the idle main session with an empty editor.", "info");
      if (!session) {
        if (action !== "attach") return ctx.ui.notify("Use /agora attach to connect this conversation.", "info");
        lifetime = new AbortController();
        manual = true;
        session = id;
      }
      if (!owns(ctx)) return;
      const options = { signal: lifetime.signal };
      const ready = () => !options.signal.aborted && owns(ctx) && idle();
      busy = true;
      try {
        if (action === "stop") {
          if (await ctx.ui.confirm("Stop Agora for this session?", "Unfinished claims will require owner review. Project links stay saved.", options)) {
            await close();
            await hideTools();
            ctx.ui.setStatus("agora", undefined);
          }
          return;
        }
        if (action === "reconnect" && client) return await client.poll();
        if (action === "reconnect" && !manual && !bridge) return await start(ctx);
        const temporary = action === "attach" || (action === "reconnect" && !client);
        if (action && !temporary && action !== "switch" && action !== "review") {
          throw new Error("Use /agora, /agora attach, /agora switch, /agora review, /agora reconnect or /agora stop.");
        }
        if (client?.assist?.assigned || (client && action === "review")) {
          if (action === "switch" || temporary) throw new Error("Finish the active claim or use /agora stop before switching.");
          await client.assist?.command(pi, client, "", ctx);
          return;
        }
        bridge ??= connect(settings, ctx.cwd);
        const { threads, project } = await bridge.request<Directory>({ op: "list", harness: settings.harness });
        if (!ready()) return;
        const review = "Review pending requests";
        const create = "Create a new thread";
        const leave = "Unlink project and stay private";
        const names = threads.map((t, i) => `${i + 1}. ${label(t.title)} [${t.id.slice(0, 8)}]`);
        const choice = await ctx.ui.select(temporary ? "Agora: attach to this conversation" : `Agora: ${label(project)}`, [
          ...(client && !action ? [review] : []), ...names, create, ...(temporary ? [] : [leave]),
        ], options);
        if (!choice || !ready()) return;
        if (choice === review && client?.assist) return await client.assist.command(pi, client, "", ctx);
        if (choice === leave) {
          if (await ctx.ui.confirm("Remove the saved link?", "Future launches here will start privately. Other active sessions keep their thread.", options) && ready()) {
            await apply(await bridge.request<State>({ op: "leave" }), ctx);
          }
          return;
        }
        const thread = threads[names.indexOf(choice)];
        const title = thread?.title ?? (await ctx.ui.input("New thread title", "Project name", options))?.trim();
        if (!title || !ready()) return;
        const scope = temporary ? "This conversation only. The saved project link will not change."
          : `${label(project)}\nFuture omp sessions here will join automatically.`;
        const note = `${scope} New agents follow all topics by default. Thread facts and incoming messages may reach your model. Agora gets activity and usage totals. The owner can share new answers or the conversation with paired browsers. A browser with conversation and steering access can answer agent questions. Switching does not clear the current chat.`;
        const verb = temporary ? "attach" : "link";
        if (!await ctx.ui.confirm(`${thread ? "" : "Create and "}${verb} ${label(title)}?`, note, options) || !ready()) return;
        await apply(await bridge.request<State>(thread ? { op: "join", thread: thread.id, temporary } : { op: "create", title, temporary }), ctx);
      } catch (error) {
        warn(ctx, error);
      } finally { busy = false; }
    },
  });
  pi.on("agent_view_changed", event => {
    focused = event.agentId === undefined;
    if (client?.assist) client.assist.focused = focused;
  });
  const detach = async () => { await Promise.all([close(), hideTools()]); };
  pi.on("session_branch", detach);
  pi.on("session_switch", detach);
  pi.on("session_shutdown", event => close(event.reason === "reload"));
}
