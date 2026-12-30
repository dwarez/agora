import type { ExtensionAPI, ExtensionContext } from "@oh-my-pi/pi-coding-agent";

export type SessionAction = { kind: "models" | "switch" | "compact"; expected: string; model?: string; offset?: number };
type Model = NonNullable<ExtensionContext["model"]>;
type Context = Pick<ExtensionContext, "model" | "models" | "compact" | "isIdle" | "hasPendingMessages" | "sessionModes" | "getPendingPlanReview">;
function label(model: Model) {
  const value = `${model.provider}/${model.id}`;
  return Buffer.byteLength(value) <= 256 && !/[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/u.test(value) ? value : undefined;
}

export class SessionActions {
  private status?: "switching" | "compacting" | "switched" | "compacted" | "failed";
  private serial = 0;

  constructor(private readonly ctx: Context, private readonly pi: Pick<ExtensionAPI, "setModel">, private readonly changed: () => void) {}

  get busy() { return this.status === "switching" || this.status === "compacting"; }

  snapshot() {
    const model = this.ctx.model && label(this.ctx.model);
    if (!model || !this.ctx.models?.list || !this.ctx.compact || !this.pi.setModel) return;
    return {model, status:this.status, serial:this.serial};
  }

  run(action: SessionAction) {
    const ctx = this.ctx;
    const modes = ctx.sessionModes?.getState();
    if (this.busy || !ctx.isIdle() || ctx.hasPendingMessages() || ctx.getPendingPlanReview?.() ||
        modes?.loop === "active" || modes?.goal === "active" || this.snapshot()?.model !== action.expected) return {result:"busy"};
    if (action.kind === "models") {
      const offset = action.offset ?? 0;
      const models: string[] = [];
      const others: string[] = [];
      const provider = ctx.model?.provider;
      for (const candidate of ctx.models.list()) {
        const name = label(candidate);
        if (name) (candidate.provider === provider ? models : others).push(name);
      }
      models.push(...others);
      return {result:"models", models:models.slice(offset, offset + 128), more:models.length > offset + 128};
    }
    let work: () => Promise<boolean>;
    if (action.kind === "switch") {
      const match = ctx.models.list().filter(m => label(m) === action.model);
      if (!action.model || match.length !== 1 || action.model === action.expected) return {result:"unavailable"};
      work = async () => await this.pi.setModel(match[0]) && !!ctx.model && label(ctx.model) === action.model;
      this.status = "switching";
    } else if (action.kind === "compact") {
      work = async () => {
        let completed = false;
        await ctx.compact({onComplete: () => { completed = true; }});
        return completed;
      };
      this.status = "compacting";
    } else return {result:"unavailable"};
    this.serial++;
    this.changed();
    void work().then(ok => {
      this.status = !ok ? "failed" : action.kind === "switch" ? "switched" : "compacted";
    }, () => { this.status = "failed"; }).finally(this.changed);
    return {result:"started"};
  }
}
