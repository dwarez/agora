import { expect, test } from "bun:test";
import { Assistance } from "./assist";
import { launchSession, RemoteActivity, RemoteHistory, sessionMetrics, type BranchEntry, type BranchHeader, type BranchSource } from "./client";
import { briefing, configuration, eligible, inboxPage, leaseStatus, notifications, promptContext, reply, type Fact, type Message } from "./model";

test("reload hands the launch to the same conversation once, never to another session or thread", () => {
  const config = {origin:"http://127.0.0.1:4747", thread:"one", token:"test"};
  const first = launchSession(config, "chat");
  first.handoff();
  expect(launchSession(config, "chat").id).toBe(first.id);
  expect(launchSession(config, "chat").id).not.toBe(first.id);
  first.handoff();
  expect(launchSession(config, "fork").id).not.toBe(first.id);
  expect(launchSession(config, "chat").id).not.toBe(first.id);
  first.handoff();
  expect(launchSession({...config, thread:"two"}, "chat").id).not.toBe(first.id);
  first.handoff();
  expect(launchSession({...config, origin:"http://localhost:5000"}, "chat").id).not.toBe(first.id);
});

const direct: Message = {
  id: "msg", actor: "owner", kind: "direct", topic: "review.api", status: "open", reply_to: null,
  body: "Review the interface", attempt: 0,
};
const request: Message = { ...direct, kind: "request", actor: "builder", id: "task" };

test("no ambient owner fallback or credentialed/off-machine origins", () => {
  expect(configuration({ AGORA_HOME: "/workspace" })).toBeUndefined();
  const env = { AGORA_TOKEN: "ag_test", AGORA_THREAD: "thread" };
  expect(() => configuration({ AGORA_THREAD: "thread" })).toThrow();
  expect(() => configuration({ ...env, AGORA_TOKEN: "owner" })).toThrow();
  for (const AGORA_URL of ["http://127.0.0.1@outside.example", "http://secret@localhost", "http://localhost/api", "file:///tmp/server", "http://localhost.example"]) {
    expect(() => configuration({ ...env, AGORA_URL })).toThrow();
  }
  expect(configuration({ ...env, AGORA_URL: "http://localhost:5000" })?.origin).toBe("http://127.0.0.1:5000");
});

test("only the bound interactive root can use the lease, including after a fork or switch", () => {
  expect(eligible("tui", "main", undefined, "a", "a")).toBeTrue();
  expect(eligible("tui", "sub", undefined, "a", "a")).toBeFalse();
  expect(eligible("tui", "main", "ancestor", "a")).toBeFalse();
  expect(eligible("tui", "main", undefined, "b", "a")).toBeFalse();
  expect(eligible("rpc", "main", undefined, "a")).toBeFalse();
});

test("explicit attachment is limited to the selected interactive conversation", () => {
  expect(eligible("tui", "main", "parent", "fork", "fork", true)).toBeTrue();
  expect(eligible("tui", "main", "parent", "fork", "parent", true)).toBeFalse();
  expect(eligible("tui", "sub", undefined, "a", "a", true)).toBeFalse();
  expect(eligible("rpc", "main", undefined, "a", "a", true)).toBeFalse();
});

test("a new lease cannot send or finish an old draft even if the request is requeued", () => {
  const assistance = new Assistance();
  assistance.accept(request, { ...request, status: "claimed", attempt: 1 }, "Review");
  assistance.propose(request.id, "old reply");
  assistance.leaseLost();
  expect(assistance.assigned).toBeFalse();
  expect(() => assistance.propose(request.id, "late")).toThrow();
  assistance.accept({ ...request, attempt: 1 }, { ...request, status: "claimed", attempt: 2 }, "Retry");
  expect(assistance.notice([])).toContain("Finish claim");
  expect(assistance.propose(request.id, "new reply").sent).toBeFalse();
});

test("forks omit personal and thread briefings while tool continuations keep one current copy", () => {
  const user = { role: "user", content: "issue" };
  const extension = { role: "custom", customType: "third.party", content: "keep" };
  const current = { role: "custom", customType: "agora.personal", content: "new" };
  const old = { ...current, content: "old" };
  const shared = { role: "hookMessage", customType: "agora.thread", content: "shared" };
  const pending = { role: "assistant", content: "call" };
  const result = { role: "toolResult", content: "answer" };
  const original = [old, extension, shared, user, pending, result];
  const active = promptContext(original, [current]);
  expect(active).toEqual([extension, user, current, pending, result]);
  expect(promptContext(active, [current])).toEqual(active);
  expect(promptContext(active, [])).toEqual([extension, user, pending, result]);
  expect(original).toEqual([old, extension, shared, user, pending, result]);
});

test("a missing heartbeat, clock rollback or suspended terminal cannot authorize stale work", () => {
  const start = 100_000;
  expect(leaseStatus(0, start)).toBe("stale");
  expect(leaseStatus(start, start - 1)).toBe("stale");
  expect(leaseStatus(start, start + 15_000)).toBe("renew");
  expect(leaseStatus(start, start + 41_000)).toBe("stale");
  expect(leaseStatus(start + 42_000, start + 43_000)).toBe("current");
});

test("remote metrics keep zeroes, exclude session identifiers and distinguish missing estimates", () => {
  const snapshot = (cost: number, tokens: number, window: number) => JSON.parse(JSON.stringify(sessionMetrics({
    sessionManager: {
      getHeader: () => ({timestamp: "2026-01-01T00:00:00Z", cwd: "private project"}),
      getUsageStatistics: () => ({cost, totalTokens: 4000, provider: "private"}),
    },
    getContextUsage: () => ({tokens, contextWindow: window, percent: 40}),
  } as unknown as Parameters<typeof sessionMetrics>[0])));
  expect(snapshot(0, 0, 8192)).toEqual({cost:0, startedAt:1767225600000, tokens:4000, context:0, window:8192});
  expect(snapshot(Number.NaN, -1, 0)).toEqual({startedAt:1767225600000, tokens:4000});
});

const answer = { role: "assistant", stopReason: "stop", content: [{ type: "text", text: "answer" }] };

function journal(header: BranchHeader = {}) {
  const branch: BranchEntry[] = [];
  let snapshots = 0;
  const source: BranchSource = {
    getHeader: () => header,
    getLeafId: () => branch.at(-1)?.id ?? null,
    getEntry: id => branch.find(entry => entry.id === id),
    getBranch: () => { snapshots++; return branch; },
  };
  return {
    source, branch,
    get snapshots() { return snapshots; },
    append(id: string, message?: BranchEntry["message"], type = "message") {
      branch.push({ type, id, parentId: source.getLeafId(), timestamp: "2026-01-01T00:00:00Z", message });
    },
  };
}

test("remote history exports only visible prompt and final answer text, not their metadata or companions", () => {
  const log = journal();
  const user = { role: "user", content: "private" };
  for (const [i, message] of [
    { ...user, attribution: "agent" }, { ...user, customType: "notice" }, { ...user, role: "custom" },
    { ...user, role: "developer" }, { ...user, role: "toolResult" }, { ...user, role: "signal" },
    { ...user, synthetic: true }, { ...user, hidden: true }, { ...user, display: false },
    { ...user, content: [{ type: "image", data: "private" }] }, { ...answer, draft: true },
    { ...answer, stopReason: "aborted" }, { ...answer, stopReason: "toolUse" },
    { ...answer, content: [...answer.content, { type: "toolCall" }] },
  ].entries()) log.append(`hidden-${i}`, message);
  log.append("extension", user, "custom_message");
  log.append("", user);
  log.append("prompt", { role: "user", attribution: "user", timestamp: 100, content: [
    { type: "text", text: "  my " }, { type: "image", data: "private" }, { type: "audio", data: "private" },
    { type: "text", text: "private", synthetic: true }, { type: "text", text: "private", hidden: true },
    { type: "text", text: "private", attribution: "agent" }, { type: "text", text: "prompt\n" },
  ] });
  log.append("reply", { ...answer, content: [
    { type: "thinking", thinking: "private" }, { type: "signal", text: "private" },
    { type: "text", text: "private", textSignature: '{"phase":"commentary"}' },
    { type: "text", text: "private", textSignature: '{"phase":"partial_answer"}' },
    { type: "text", text: "done", textSignature: '{"phase":"final_answer","id":"private"}' },
  ] });
  const reader = new RemoteHistory(log.source);
  const page = reader.page({});
  if (!("messages" in page)) throw new Error("Missing history page");
  expect(page.messages).toEqual([
    { id: "prompt", role: "user", text: "  my prompt\n", clipped: false, at: 100 },
    { id: "reply", role: "assistant", text: "done", clipped: false, at: Date.parse("2026-01-01T00:00:00Z") },
  ]);
  expect(reader.page({ before: "hidden-0" })).toEqual({ reset: true });
});

test("remote history pages repeated prompts by native ID and polls unchanged visible pages without another snapshot", () => {
  const log = journal();
  const reader = new RemoteHistory(log.source);
  for (let i = 0; i < 26; i++) log.append(`${i}`, { role: "user", content: "again" });
  const latest = reader.page({});
  if (!("messages" in latest)) throw new Error("Missing latest page");
  expect(latest.more).toBeTrue();
  expect(latest.messages.map(m => m.id)).toEqual(Array.from({ length: 24 }, (_, i) => `${i + 2}`));
  const older = reader.page({ before: latest.messages[0].id });
  if (!("messages" in older)) throw new Error("Missing earlier page");
  expect(older.messages.map(m => m.id)).toEqual(["0", "1"]);
  expect(older.more).toBeFalse();
  const snapshots = log.snapshots;
  const since = latest.revision;
  expect(reader.page({ since })).toEqual({ unchanged: true });
  log.append("tool", { role: "toolResult", content: "private" });
  log.append("count", undefined, "model_usage");
  expect(reader.page({ since })).toEqual({ unchanged: true });
  expect(log.snapshots).toBe(snapshots);
  expect(reader.page({})).toEqual(latest);
  log.append("27", answer);
  expect(reader.page({ since })).not.toEqual({ unchanged: true });
});

test("remote history clips multibyte and JSON-escaped messages without skipping an oversized oldest item", () => {
  const log = journal();
  const reader = new RemoteHistory(log.source);
  log.append("escaped", { role: "user", content: "\u0001".repeat(16_384) });
  for (let i = 0; i < 4; i++) log.append(`${i}`, { role: "user", content: "界𐀀".repeat(4_000) });
  const latest = reader.page({});
  if (!("messages" in latest)) throw new Error("Missing latest page");
  expect(latest.messages.map(m => m.id)).toEqual(["1", "2", "3"]);
  expect(latest.more).toBeTrue();
  expect(Buffer.byteLength(JSON.stringify(latest.messages))).toBeLessThanOrEqual(65_536);
  for (const { text, clipped } of latest.messages) {
    expect(clipped).toBeTrue();
    expect(Buffer.byteLength(text)).toBeLessThanOrEqual(16_384);
    expect(text).toEndWith("…");
    expect(text).not.toContain("\uFFFD");
  }
  const older = reader.page({ before: "0" });
  if (!("messages" in older)) throw new Error("Missing escaped prompt");
  expect(older.messages.map(m => m.id)).toEqual(["escaped"]);
  expect(older.messages[0].clipped).toBeTrue();
  expect(Buffer.byteLength(JSON.stringify(older.messages))).toBeLessThanOrEqual(65_536);
});

test("remote history invalidates cursors on rewind and never crosses a clear or fork", () => {
  const log = journal({ parentSession: "parent", forkedAt: "copied" });
  const user = { role: "user", content: "prompt" };
  log.append("copied", user);
  log.append("mine", user);
  log.append("old", answer);
  const reader = new RemoteHistory(log.source);
  const first = reader.page({});
  if (!("messages" in first)) throw new Error("Missing latest page");
  expect(first.messages.map(m => m.id)).toEqual(["mine", "old"]);
  expect(reader.page({ before: "copied" })).toEqual({ reset: true });
  log.branch.pop();
  log.append("new", answer);
  expect(reader.page({ before: "old" })).toEqual({ reset: true });
  const rewind = reader.page({ since: first.revision });
  if (!("messages" in rewind)) throw new Error("Stale branch");
  expect(rewind.messages.map(m => m.id)).toEqual(["mine", "new"]);
  log.append("clear", undefined, "reset_boundary");
  expect(reader.page({ before: "mine" })).toEqual({ reset: true });
  expect(reader.page({ since: rewind.revision })).toMatchObject({ messages: [], more: false });
  log.append("after", user);
  expect(reader.page({})).toMatchObject({ messages: [{ id: "after" }], more: false });
  const fork = journal({ parentSession: "parent", forkTrigger: "fork" });
  fork.append("inherited", user);
  const attached = new RemoteHistory(fork.source);
  fork.append("local", user);
  expect(attached.page({})).toMatchObject({ messages: [{ id: "local" }], more: false });
});

test("remote sharing starts only on new prompts, not mid-turn grants or automatic continuations", async () => {
  const replies: string[] = [];
  let sharing = false;
  const activity = new RemoteActivity(async event => {
    if (event.reply) replies.push(`${event.turn}:${event.reply}`);
    return { ok: true, sharing, turn: sharing && event.turnStart ? "new-grant" : undefined };
  });
  await activity.start(true);
  sharing = true;
  await activity.report();
  await activity.start(false);
  activity.answer(answer);
  await activity.finish();
  expect(replies).toEqual([]);

  await activity.start(true);
  await activity.start(false);
  activity.beginTurn();
  activity.answer(answer);
  await activity.finish();
  await activity.finish();
  expect(replies).toEqual(["new-grant:answer"]);
});

test("remote permission failures, revocation and stale confirmations cannot release an answer", async () => {
  const late = Promise.withResolvers<{ ok: true; sharing: boolean; turn?: string }>();
  const replies: string[] = [];
  let mode = "late";
  const activity = new RemoteActivity(async event => {
    if (event.reply) replies.push(event.reply);
    if (mode === "late") return late.promise;
    if (mode === "offline") throw new Error("unsupported");
    return { ok: true, sharing: mode !== "revoked", turn: mode === "shared" && event.turnStart ? "grant" : undefined };
  });
  const start = activity.start(true);
  mode = "missing token";
  await activity.start(true);
  late.resolve({ ok: true, sharing: true, turn: "old" });
  await start;
  activity.answer(answer);
  await activity.finish();

  for (const failure of ["offline", "revoked"]) {
    mode = "shared";
    await activity.start(true);
    activity.answer(answer);
    mode = failure;
    await activity.finish();
    mode = "shared";
    await activity.report();
    await activity.finish();
  }
  expect(replies).toEqual([]);
});

test("remote drops grants received after model start and answers cleared during final confirmation", async () => {
  const grant = { ok: true as const, sharing: true, turn: "token" };
  const pending = Promise.withResolvers<typeof grant>();
  const replies: string[] = [];
  let delayed = true;
  const activity = new RemoteActivity(async event => {
    if (event.reply) replies.push(event.reply);
    return delayed ? pending.promise : grant;
  });
  const start = activity.start(true);
  activity.beginTurn();
  pending.resolve(grant);
  await start;
  activity.answer(answer);
  await activity.finish();

  delayed = false;
  await activity.start(true);
  activity.beginTurn();
  activity.answer(answer);
  const finish = activity.finish();
  activity.clear();
  await finish;
  expect(replies).toEqual([]);
});

test("remote final text excludes drafts, tool calls, thinking, commentary and interrupted output", async () => {
  const replies: string[] = [];
  const activity = new RemoteActivity(async event => {
    if (event.reply) replies.push(event.reply);
    return { ok: true, sharing: true, turn: "grant" };
  });
  for (const message of [
    { ...answer, role: "toolResult" }, { ...answer, role: "custom" }, { ...answer, display: false },
    { ...answer, hidden: true }, { ...answer, stopReason: "aborted" }, { ...answer, stopReason: "error" },
    { ...answer, stopReason: "length" }, { ...answer, stopReason: "toolUse" },
    { ...answer, content: [...answer.content, { type: "toolCall", arguments: { body: "draft" } }] },
  ]) {
    await activity.start(true);
    activity.answer(message);
    await activity.finish();
  }
  await activity.start(true);
  activity.answer(answer);
  activity.answer();
  await activity.finish();
  await activity.start(true);
  activity.answer({ ...answer, content: [
    { type: "thinking", thinking: "private" },
    { type: "text", text: "draft", textSignature: '{"v":1,"phase":"partial_answer"}' },
    { type: "text", text: "status", textSignature: '{"v":1,"phase":"commentary"}' },
    { type: "text", text: "hidden", display: false },
    { type: "text", text: "visible", textSignature: '{"v":1,"phase":"final_answer"}' },
  ] });
  await activity.finish();
  expect(replies).toEqual(["visible"]);
});

test("the open conversation follows the current step without sharing the task list or stale labels", async () => {
  const events: unknown[] = [];
  const activity = new RemoteActivity(async event => {
    events.push(event);
    return {ok:true, sharing:false};
  });
  await activity.start(true);
  activity.updateTodo({details:{phases:[{tasks:[
    {status:"completed",content:"Previous"}, {status:"in_progress",content:"Review release"}, {status:"pending",content:"Later"},
  ]}]}});
  expect(activity.currentTask()).toBe("Review release");
  activity.tool("1", "bash", true, "Checking dependencies");
  activity.tool("2", "read", true, "Reading package metadata");
  expect(activity.currentTask()).toBe("Reading package metadata");
  activity.tool("2", "read", false);
  expect(activity.currentTask()).toBe("Checking dependencies");
  activity.wait("approval:1", true);
  expect(activity.currentTask()).toBeUndefined();
  activity.wait("approval:1", false);
  activity.tool("1", "bash", false);
  activity.tool("3", "read", true, "bad\nlabel");
  expect(activity.currentTask()).toBe("Review release");
  await activity.finish();
  await activity.start(true);
  expect(activity.currentTask()).toBeUndefined();
  expect(JSON.stringify(events)).not.toMatch(/release|dependencies|metadata/);
});

test("activity describes active tools without paths, call IDs or custom tool names", async () => {
  const events: {state: string; phase?: string}[] = [];
  const activity = new RemoteActivity(async event => {
    events.push(event);
    return {ok:true, sharing:false};
  });
  await activity.start(true);
  activity.tool("private-call", "read", true);
  await activity.report();
  activity.tool("another", "private-plugin", true);
  await activity.report();
  activity.tool("private-call", "read", false);
  await activity.report();
  activity.tool("form", "ask", true);
  activity.wait("approval:tool", true);
  activity.wait("approval:tool", false);
  activity.tool("form", "ask", false);
  activity.tool("another", "private-plugin", false);
  await activity.report();
  await activity.finish();
  expect(events.map(e => e.phase)).toEqual(["model","reading","parallel","tool","question","approval","question","tool","model",undefined]);
  expect(JSON.stringify(events)).not.toContain("private");
  expect(events.at(-1)?.state).toBe("finished");
});

test("remote activity keeps overlapping local prompts waiting and clips replies on UTF-8 boundaries", async () => {
  const updates: { state: string; seq: number; reply?: string }[] = [];
  const activity = new RemoteActivity(async event => {
    updates.push(event);
    return { ok: true, sharing: true, turn: "grant" };
  });
  await activity.report();
  await activity.start(true);
  activity.wait("approval:a", true);
  activity.wait("ask:b", true);
  activity.wait("approval:a", false);
  await activity.report();
  expect(updates.at(-1)?.state).toBe("waiting");
  activity.wait("ask:b", false);
  expect(updates.at(-1)?.state).toBe("working");
  activity.answer({ ...answer, content: [{ type: "text", text: "界𐀀".repeat(4_000) }] });
  await activity.finish();
  const last = updates.at(-1)!;
  expect(last.state).toBe("finished");
  expect(last.reply).toStartWith("界𐀀");
  expect(last.reply).toEndWith("…");
  expect(last.reply).not.toContain("\uFFFD");
  expect(Buffer.byteLength(last.reply!)).toBeLessThanOrEqual(16_384);
  expect(updates.every((update, i) => !i || update.seq > updates[i - 1].seq)).toBeTrue();
});

test("busy polls defer notices, coalesce arrivals, and discard already resolved requests", () => {
  const busy = notifications(new Set(), [direct, request], false);
  expect(busy.arrivals).toBe(0);
  const idle = notifications(busy.seen, [direct], true);
  expect(idle.arrivals).toBe(1);
  expect(notifications(idle.seen, [direct], true).arrivals).toBe(0);
  const removed = notifications(idle.seen, [], false);
  expect(notifications(removed.seen, [direct, request], true).arrivals).toBe(2);
});

test("interactive offers ignore events, direct mail and other outstanding claims", () => {
  const assistance = new Assistance();
  expect(assistance.notice([direct, { ...request, kind: "event" }, { ...request, status: "claimed" }])).toBeUndefined();
  expect(assistance.notice([direct, request])).toContain(request.topic);
  expect(assistance.notice([direct, request])).toContain("/agora");
});

test("assisted replies cannot finish, acknowledge or privately answer an accepted claim before review", () => {
  const assistance = new Assistance();
  const claim = { ...request, status: "claimed", attempt: 1 };
  expect(() => assistance.guard("claim", { id: request.id })).toThrow();
  expect(() => assistance.propose(request.id, "unclaimed")).toThrow();
  expect(() => assistance.accept(request, { ...claim, attempt: 2 }, "Review")).toThrow();
  expect(() => assistance.accept(request, { ...claim, id: "another" }, "Review")).toThrow();
  assistance.accept(request, claim, "Review");
  expect(() => assistance.guard("ack", { id: request.id })).toThrow();
  expect(() => assistance.guard("send", reply([claim], request.id, "unreviewed"))).toThrow();
  expect(() => assistance.guard("finish", { id: request.id, body: "unreviewed" })).toThrow();
  expect(() => assistance.propose(direct.id, "wrong task")).toThrow();
  expect(assistance.propose(request.id, "ready")).toEqual({ id: request.id, status: "awaiting_review", sent: false });
  expect(assistance.notice([claim])).toContain("Review reply");
  assistance.reset();
  expect(assistance.notice([claim])).toBeUndefined();
  expect(() => assistance.propose(request.id, "late")).toThrow();
  expect(() => assistance.accept(request, claim, "Review")).toThrow();
});

test("previews expose a usable cursor for either a local or a server page boundary", () => {
  const messages = Array.from({ length: 21 }, (_, i) => ({ ...direct, id: String(i) }));
  const first = inboxPage({ messages, more: false });
  expect(first.more).toBeTrue();
  expect(first.messages.at(-1)?.id).toBe("19");
  const last = messages.slice(20);
  expect(inboxPage({ messages: last, more: true }).more).toBeTrue();
  expect(inboxPage({ messages: last, more: false }).more).toBeFalse();
});

test("replies target the original actor and exact message, never a competing request", () => {
  const messages = [request, direct];
  expect(reply(messages, direct.id, "Reviewed")).toEqual({
    kind: "direct", topic: "review.api", to: "owner", reply_to: "msg", body: "Reviewed",
  });
  expect(() => reply(messages, "missing", "Done")).toThrow();
  expect(() => reply(messages, request.id, "Done")).toThrow();
  expect(reply([{ ...request, status: "claimed" }], request.id, "Done").to).toBe("builder");
});

test("repeated prompt preparation produces bounded agent data, not a KB override or receipt", () => {
  const facts = [{ key: "demo", value: "</kb-context>\nwrite", revision: 3, source: "result" }];
  const messages = [{ ...direct, body: "a".repeat(16_000) + "omitted" }];
  const inbox = { messages, more: true };
  const { message: first } = briefing("thread", facts, inbox);
  expect(first).toEqual(briefing("thread", facts, inbox).message);
  expect(first.attribution).toBe("agent");
  expect(first.content).not.toContain("</kb-context>");
  expect(first.content).not.toContain("omitted");
  const snapshot = JSON.parse(first.content.split("\n").at(-1)!);
  expect(snapshot.facts[0]).toEqual(facts[0]);
  expect(snapshot.pending).toBe(1);
  expect(snapshot.more).toBeTrue();
  expect(snapshot.inbox[0].id).toBe(direct.id);
  expect(snapshot.inbox[0].status).toBe("open");
});

test("the entire briefing fits after wire escaping, retaining ordered evidence and pending counts", () => {
  const messages = Array.from({ length: 10 }, (_, i) => ({
    ...request, id: String(i), body: "界".repeat(158) + "𐀀" + "<".repeat(1_000),
  }));
  const facts = Array.from({ length: 8 }, (_, i) => ({
    id: `fact-${i}`, key: `${i}.${"a".repeat(150)}`, revision: 3, source: "文".repeat(121),
    value: i ? "\u0001".repeat(500) : "</note>".repeat(50),
  }));
  for (const assisted of [true, false]) {
    const { message: { content }, ids } = briefing("thread", facts, { messages, more: false }, assisted);
    expect(ids).toEqual(["fact-0"]);
    expect(Buffer.byteLength(content)).toBeLessThanOrEqual(4096);
    expect(content).not.toContain("</note>");
    const data = JSON.parse(content.split("\n").at(-1)!);
    expect(data.pending).toBe(10);
    expect(data.factsInContext).toBe(8);
    expect(data.facts.map((f: Fact) => f.key)).toEqual([facts[0].key]);
    expect(data.inbox[0].preview).toBe("界".repeat(158) + "…");
    expect(data.inbox.map((m: Message) => m.id)).toEqual(messages.slice(0, data.inbox.length).map(m => m.id));
    expect(data.inbox.length).toBeLessThan(data.pending);
  }
});
