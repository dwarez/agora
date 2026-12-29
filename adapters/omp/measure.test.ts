import { expect, test } from "bun:test";
import { counters } from "./measure";

test("ephemeral workload distinguishes changed tasks without including private text", () => {
  const user = (content: unknown, extra = {}) => counters({ type: "message", message: { role: "user", content, ...extra } });
  const input = user("private instruction");
  expect(input).toEqual(user([{ type: "text", text: "private instruction" }]));
  expect(input).not.toEqual(user("different"));
  expect(input).not.toEqual(user("private instruction", { historyRewriteAt: 123 }));
  expect(JSON.stringify(user("private instruction", { richText: [{ type: "md", data: "private draft" }] }))).not.toContain("private");
  expect(JSON.stringify(user([{ type: "image", data: "private image" }]))).toContain('[null]');
});

test("billing, vault detection and result size survive without prompts, answers or tool bodies", () => {
  const rows = [
    counters({ type: "message", message: { role: "assistant", model: "m", provider: "p", content: [
      { type: "thinking", thinking: "private" }, { type: "text", text: "private" },
      { type: "toolCall", name: "agora_journal_append", id: "k", arguments: { body: "private" } },
    ], usage: { input: 5, cost: { total: 0.125 }, aiuMissing: true, extra: "private" } } }),
    counters({ type: "message", message: { role: "toolResult", content: [{ type: "text", text: "privateΩ" }], details: { body: "private" } } }),
    counters({ type: "custom", customType: "committed-head", data: { systemPrompt: ["<kb-context mode=\"lean\">private</kb-context>"] } }),
    counters({ type: "model_usage", model: "aux", usage: { tokensMissing: true }, description: "private" }),
    counters({ type: "custom", customType: "private", data: "private" }),
  ];
  const result = JSON.stringify(rows);
  expect(result).not.toContain("private");
  expect(JSON.parse(result)).toMatchObject([
    { message: { usage: { aiuMissing: true, cost: { total: 0.125 } } } },
    { message: { size: { chars: 8, bytes: 9 } } }, { hasVault: true },
    { model: "aux", usage: { tokensMissing: true } }, { type: "custom" },
  ]);
});
