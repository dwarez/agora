import { expect, test } from "bun:test";
import { briefing, configuration, eligible, inboxPage, leaseStatus, notifications, reply, type Message } from "./model";

const direct: Message = {
  id: "msg", actor: "owner", kind: "direct", topic: "review.api", status: "open", reply_to: null,
  body: "Review the interface",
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

test("a missing heartbeat, clock rollback or suspended terminal cannot authorize stale work", () => {
  const start = 100_000;
  expect(leaseStatus(0, start)).toBe("stale");
  expect(leaseStatus(start, start - 1)).toBe("stale");
  expect(leaseStatus(start, start + 15_000)).toBe("renew");
  expect(leaseStatus(start, start + 41_000)).toBe("stale");
  expect(leaseStatus(start + 42_000, start + 43_000)).toBe("current");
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
  const first = briefing("thread", facts, inbox);
  expect(first).toEqual(briefing("thread", facts, inbox));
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
