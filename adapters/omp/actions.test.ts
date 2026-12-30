import { expect, test } from "bun:test";
import { SessionActions } from "./actions";

function session(success = false) {
  const models = ["first", "second"].map(provider => ({provider, id:"shared", headers:{private:"secret"}}));
  const compact = Promise.withResolvers<void>();
  const ctx = {model:models[0], models:{list:() => models}, isIdle:() => true, hasPendingMessages:() => false,
    compact:async ({onComplete}:{onComplete:() => void}) => { await compact.promise; if (success) onComplete(); }};
  const pi = {setModel:async (model:typeof ctx.model) => {ctx.model = model; return true;}};
  const done = Promise.withResolvers<void>();
  const actions = new SessionActions(ctx as unknown as ConstructorParameters<typeof SessionActions>[0], pi as unknown as ConstructorParameters<typeof SessionActions>[1], () => {
    if (!actions.busy) done.resolve();
  });
  return {actions,ctx,compact,done:done.promise};
}

const expected = "first/shared";
test("only switch to an exact authenticated model and never expose provider configuration", async () => {
  const {actions,ctx,done} = session();
  expect(actions.run({kind:"models",expected})).toEqual({result:"models",models:[expected,"second/shared"],more:false});
  const change = {kind:"switch",expected,model:"second/shared"} as const;
  expect(actions.run({...change,model:"third/shared"}).result).toBe("unavailable");
  expect(actions.run({...change,expected:"old/shared"}).result).toBe("busy");
  expect(ctx.model.provider).toBe("first");
  expect(actions.run(change).result).toBe("started");
  await done;
  expect(ctx.model.provider).toBe("second");
  expect(actions.snapshot()?.status).toBe("switched");
});

test("a resolved compact without a completion callback is not a successful summary", async () => {
  for (const success of [false,true]) {
    const {actions,compact,done} = session(success);
    expect(actions.run({kind:"compact",expected}).result).toBe("started");
    compact.resolve();
    await done;
    expect(actions.snapshot()?.status).toBe(success ? "compacted" : "failed");
  }
});

test("compaction excludes simultaneous changes and reports failure without leaking provider errors", async () => {
  const {actions,ctx,compact,done} = session();
  const action = {kind:"compact",expected} as const;
  ctx.hasPendingMessages = () => true;
  expect(actions.run(action).result).toBe("busy");
  ctx.hasPendingMessages = () => false;
  expect(actions.run(action).result).toBe("started");
  expect(actions.snapshot()?.status).toBe("compacting");
  expect(actions.run({kind:"switch",model:"second/shared",expected}).result).toBe("busy");
  compact.reject(new Error("secret"));
  await done;
  expect(actions.snapshot()).toEqual({model:expected,status:"failed",serial:1});
});
