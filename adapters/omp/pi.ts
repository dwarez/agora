import type { ExtensionAPI, ExtensionContext, ExtensionEvent, ToolDefinition } from "@earendil-works/pi-coding-agent";
import type { Settings } from "./automatic";
import { automatic as install, bootstrap as launch, named } from "./index";
import { schemas } from "./schema";

function usageFor(source: ExtensionContext["sessionManager"]) {
  let leaf: string | null | undefined;
  let totals: {cost: number; totalTokens: number};
  return () => {
    if (leaf === source.getLeafId() && totals) return totals;
    leaf = source.getLeafId();
    let cost = 0, totalTokens = 0;
    for (const entry of source.getEntries()) {
      const item = entry.type === "message" ? entry.message : entry;
      if (!("usage" in item) || !item.usage) continue;
      const usage = item.usage;
      cost += usage.cost?.total ?? 0;
      totalTokens += usage.totalTokens ?? usage.input + usage.output + usage.cacheRead + usage.cacheWrite;
    }
    return totals = { cost, totalTokens };
  };
}

function context(ctx: ExtensionContext) {
  const source = ctx.sessionManager;
  return {
    mode:ctx.mode, hasUI:ctx.hasUI, cwd:ctx.cwd, ui:ctx.ui, agent:{kind:"main"},
    isIdle: () => ctx.isIdle(), hasPendingMessages: () => ctx.hasPendingMessages(),
    getContextUsage: () => ctx.getContextUsage(),
    get model() { return ctx.model; },
    models:{list: () => ctx.modelRegistry.getAvailable()},
    compact({onComplete}: {onComplete(): void}) {
      const {promise, resolve, reject} = Promise.withResolvers<void>();
      ctx.compact({onComplete() { onComplete(); resolve(); }, onError:reject});
      return promise;
    },
    sessionManager:{
      getSessionId: () => source.getSessionId(), getHeader: () => source.getHeader(),
      getLeafId: () => source.getLeafId(), getBranch: () => source.getBranch(),
      getEntry: (id: string) => source.getEntry(id), getUsageStatistics:usageFor(source),
    },
    setTimeout, clearTimer:clearTimeout,
  };
}

const events = ["session_start", "session_shutdown", "before_agent_start", "agent_start", "agent_end",
  "context", "turn_start", "turn_end", "tool_execution_start", "tool_execution_end"];

type Context = ReturnType<typeof context>;
type Handler = (event: unknown, ctx: Context) => unknown;
type Tool = Pick<ToolDefinition, "name" | "description" | "label"> & {
  parameters: ReturnType<typeof schemas.object>;
  execute(id: string, args: unknown, signal: AbortSignal | undefined, update: unknown, ctx: Context): ReturnType<ToolDefinition["execute"]>;
};

function host(pi: ExtensionAPI) {
  const listen = pi.on as (name: string, handle: (event: ExtensionEvent, ctx: ExtensionContext) => unknown) => void;
  const api = {
    zod: schemas,
    getFlag: pi.getFlag, registerFlag: pi.registerFlag, appendEntry: pi.appendEntry,
    getActiveTools: pi.getActiveTools, setActiveTools: pi.setActiveTools, setModel: pi.setModel,
    on(name: string, handler: Handler) {
      if (!events.includes(name)) return;
      listen(name, (event, ctx) => {
        if (event.type === "session_start" && !["startup", "reload"].includes(event.reason)) return;
        if (event.type === "before_agent_start") {
          if ("messageType" in event && event.messageType === "custom") return;
          return handler({reason:"prompt"}, context(ctx));
        }
        return handler(event, context(ctx));
      });
    },
    registerTool(tool: Tool) {
      pi.registerTool({
        name:tool.name, label:tool.label, description:tool.description, parameters:tool.parameters.type,
        execute:(id, args, signal, update, ctx) => tool.execute(id, args, signal, update, context(ctx)),
      });
    },
    registerCommand(name: string, command: {description: string; handler(args: string, ctx: Context): Promise<void>}) {
      pi.registerCommand(name, {...command, handler:(args, ctx) => command.handler(args, context(ctx))});
    },
    async sendUserMessage(content: string, options: {attribution: string}) {
      if (options.attribution === "agent") {
        pi.sendMessage({customType:"agora.assignment", content, display:true}, {triggerTurn:true});
      } else {
        pi.sendUserMessage(content, {deliverAs:"steer", expandPromptTemplates:false});
      }
    },
  };
  // The shared adapter is typed against omp's wider API. Only the operations
  // above cross the Pi boundary; Pi never loads omp or its dependencies.
  return api as unknown as Parameters<typeof install>[0];
}

export function automatic(pi: ExtensionAPI, settings: Settings) {
  install(host(pi), {...settings, harness:"pi"});
}

export function bootstrap(pi: ExtensionAPI, path: string) {
  launch(host(pi), path, "pi");
}

export default function agora(pi: ExtensionAPI) {
  named(host(pi), process.env, "pi");
}
