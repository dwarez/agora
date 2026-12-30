import { expect, test } from "bun:test";
import type { ExtensionAPI, ExtensionContext } from "@oh-my-pi/pi-coding-agent";
import { RemoteQuestions } from "./questions";

const html = `<form><p>Choose the <strong>storage</strong> &amp; rollout.</p>
  <fieldset><legend>Store?</legend>
    <label><input type="radio" name="db" value="sql" checked required> SQLite</label>
    <label><input type="radio" name="db" value="log"> Append <em>only</em></label>
  </fieldset>
  <p>Rollout?</p>
  <input type="checkbox" id="preview" name="targets" value="pre"><label for="preview">Preview</label>
  <label><input type="checkbox" name="targets" value="all" disabled> Broad</label>
  <label><input type="checkbox" name="targets" value="dev"> Development</label>
  <label>Notes<textarea name="notes" placeholder="why?">a &lt; b</textarea></label>
</form>`;
const simple = `<form><label>Reply <input name="reply" required></label></form>`;
const localAnswer = { content: [{ type: "text" as const, text: "Local only" }], details: { timedOut: true, answers: [] } };

type Tool = Parameters<ExtensionAPI["registerTool"]>[0];
function session() {
  const questions = new RemoteQuestions();
  let tool: Tool;
  let connection: string | undefined = "live";
  const pi = {
    getActiveTools: () => ["ask"],
    getAllTools: () => [{ name: "ask", description: "Form", parameters: {}, sourceInfo: { source: "builtin", path: "<builtin:ask>" } }],
    registerTool(registered: Tool) {
      if (tool) throw new Error("Second registration");
      tool = registered;
    },
  } as unknown as ExtensionAPI;
  const active = () => connection;
  questions.install(pi, active);
  questions.install(pi, active);
  function ask(form: string, kind = "main", earlier?: Promise<void>) {
    const outer = new AbortController();
    const steering = new AbortController();
    const native = Promise.withResolvers<typeof localAnswer>();
    let signal: AbortSignal;
    const ctx = {
      hasUI: true, mode: "tui", agent: { kind },
      toolContext: { hasUI: true, toolCall: { steeringSignal: steering.signal, earlierSettled: () => earlier } },
      abort() { throw new Error("Unexpected session abort"); },
      invokeTool(args: { html: string }, options?: { signal: AbortSignal }) {
        expect(args.html).toBe(form);
        signal = options?.signal ?? outer.signal;
        signal.addEventListener("abort", () => native.reject(new Error("Interrupted")), { once: true });
        return native.promise;
      },
    } as unknown as ExtensionContext;
    const result = tool.execute("same-id", { html: form }, outer.signal, undefined, ctx);
    return { result, native, outer, steering, get signal() { return signal; } };
  }
  return { ask, questions, link(next?: string) { connection = next; } };
}

test("install does not enable a disabled tool or take over another extension's ask", () => {
  for (const [enabled, source, path] of [
    [false, "builtin", "<builtin:ask>"], [true, "builtin", "/extensions/custom.ts"], [true, "extension", "<builtin:ask>"],
  ]) {
    const active = enabled ? ["ask"] : [];
    const pi = {
      getActiveTools: () => active,
      getAllTools: () => [{ name: "ask", sourceInfo: { source, path } }],
      registerTool() { active.push("overridden"); },
    } as unknown as ExtensionAPI;
    new RemoteQuestions().install(pi, () => "live");
    expect(active).toEqual(enabled ? ["ask"] : []);
  }
});

test("remote answer is a native result, resolves once and closes only its dialog", async () => {
  const { questions, ask } = session();
  const run = ask(html);
  const question = questions.current("live")!;
  expect(question.intro).toBe("Choose the storage & rollout.");
  expect(question.fields).toEqual([
    { name: "db", label: "Store?", type: "radio", options: [
      { value: "sql", label: "SQLite", selected: true }, { value: "log", label: "Append only" },
    ], other: true, required: true },
    { name: "targets", label: "Rollout?", type: "checkbox", options: [
      { value: "pre", label: "Preview" }, { value: "all", label: "Broad", disabled: true }, { value: "dev", label: "Development" },
    ], other: true },
    { name: "notes", label: "Notes", type: "textarea", placeholder: "why?", value: "a < b" },
  ]);
  const data = { db: "log", targets: ["dev", " custom ", "pre"], notes: "reason\nmore" };
  expect(questions.current("other")).toBeUndefined();
  expect(questions.answer("other", question.id, data)).toBeFalse();
  expect(questions.answer("live", "stale", data)).toBeFalse();
  expect(questions.answer("live", question.id, data)).toBeTrue();
  expect(questions.current("live")).toBeUndefined();
  expect(questions.answer("live", question.id, data)).toBeFalse();
  expect(run.signal.aborted).toBeTrue();
  expect(run.outer.signal.aborted).toBeFalse();
  expect(await run.result).toEqual({
    content: [{ type: "text", text: `User answers:\n${JSON.stringify({ ...data, targets: ["pre", "dev", "custom"] }, null, 2)}` }],
    details: { answers: [
      { name: "db", question: "Store?", answer: "Append only" },
      { name: "targets", question: "Rollout?", answer: "Preview, Development, Other: custom" },
      { name: "notes", question: "Notes", answer: "reason\nmore" },
    ] },
  });
  const next = ask(simple);
  expect(questions.current("live")!.id).not.toBe(question.id);
  expect(questions.answer("live", question.id, { reply: "stale" })).toBeFalse();
  next.native.resolve(localAnswer);
  expect(await next.result).toBe(localAnswer);
});

test("invalid data leaves the dialog open; disabled values cannot be submitted as Other", async () => {
  const { questions, ask } = session();
  const run = ask(html);
  const id = questions.current("live")!.id;
  const valid = { db: " own ", targets: [], notes: "" };
  for (const bad of [null, [], { ...valid, db: undefined }, { ...valid, db: [] }, { ...valid, db: " " },
    { ...valid, targets: "pre" }, { ...valid, targets: ["pre", "pre"] }, { ...valid, targets: ["all"] },
    { ...valid, targets: [" all "] }, { ...valid, targets: ["own", "another"] }, { ...valid, notes: { text: "no" } },
    { ...valid, notes: "\x1b[2J" }, { ...valid, notes: "界".repeat(4096) }, { ...valid, unexpected: 5 }]) {
    expect(questions.answer("live", id, bad)).toBeFalse();
  }
  expect(run.signal.aborted).toBeFalse();
  expect(questions.answer("live", id, valid)).toBeTrue();
  expect((await run.result).details).toMatchObject({ answers: [{ answer: "Other: own" }, { answer: "" }, { answer: "" }] });
});

test("single checkbox, select, multiple, number and text keep distinct value types", async () => {
  const { questions, ask } = session();
  const run = ask(`<form><label><input name="check" type="checkbox">Enabled</label>
    <label>Single<select name="one"><option disabled>Zero</option><option value="1">One</option></select></label>
    <select name="many" multiple required><option>Alpha</option><option selected>Beta</option></select>
    <input type="number" required name="batch_size" value="2"><input name="tag"></form>`);
  const { id, fields } = questions.current("live")!;
  expect(fields[1].options?.[1]).toEqual({ label: "One", value: "1", selected: true });
  expect(fields[2].options?.[1]).toEqual({ label: "Beta", value: "Beta", selected: true });
  const data = { one: "1", many: ["Alpha"], batch_size: 0, tag: "" };
  for (const bad of [{ check: true }, { check: ["on"] }, { check: "other" }, { one: "Zero" }, { one: "X" },
    { many: "Beta" }, { many: [] }, { many: ["custom"] }, { batch_size: Infinity }, { batch_size: "5" }, { tag: true }]) {
    expect(questions.answer("live", id, { ...data, ...bad })).toBeFalse();
  }
  expect(questions.answer("live", id, data)).toBeTrue();
  expect((await run.result).content[0]).toEqual({ type: "text", text: `User answers:\n${JSON.stringify(data, null, 2)}` });
});

test("booldeck accepts booleans and skips, with native verdict labels", async () => {
  const { questions, ask } = session();
  const run = ask(`<form><p>Which?</p><booldeck yes="Fix" no="Keep"><card name="a">First</card>
    <card name="b" no="Skip it"><p>Second</p></card><card name="c">Last</card></booldeck></form>`);
  const { id } = questions.current("live")!;
  expect(questions.answer("live", id, { a: "true" })).toBeFalse();
  expect(questions.answer("live", id, { a: true, b: false })).toBeTrue();
  expect((await run.result).details).toEqual({ answers: [
    { name: "a", question: "First", answer: "Fix" }, { name: "b", question: "Second", answer: "Skip it" },
    { name: "c", question: "Last", answer: "" },
  ] });
});

test("private, unsupported, ambiguous and oversized questions never leave the terminal", async () => {
  const { questions, ask } = session();
  for (const content of [
    `<input type="hidden" name="secret" value="private">`, `<input name="secret" type="password">`,
    `<label for="x"><span><input id="x" type="hidden" name="secret" value="private"></span></label>`,
    `<input name="secret" disabled>`, `<label hidden>private</label>`, `<script>private</script>`,
    `<input name="__proto__">`, `<input name="x" pattern=".*">`, `<input name="x" onchange="a()">`,
    `<input name="x"><input name="x">`, `<input name="${"界".repeat(43)}">`, `<p>${"界".repeat(8192)}</p>`,
    `<fieldset><input name="x" type="radio"><input name="y" type="radio"></fieldset>`,
    `<booldeck><card name="x">X</card></booldeck>`, Array.from({ length: 24 }, (_, i) => `<input name="q${i}">`).join(""),
    `<select name="x">${Array.from({ length: 65 }, (_, i) => `<option>${i}</option>`).join("")}</select>`,
  ]) {
    const run = ask(`<form><input name="public">${content}</form>`);
    expect(questions.current("live")).toBeUndefined();
    run.native.resolve(localAnswer);
    expect(await run.result).toBe(localAnswer);
  }
});

test("unlinked, subagent and replaced connections cannot take over an open ask", async () => {
  const { questions, ask, link } = session();
  const sub = ask(simple, "sub");
  expect(questions.current("live")).toBeUndefined();
  sub.native.resolve(localAnswer);
  await sub.result;
  link();
  const unlinked = ask(simple);
  link("live");
  expect(questions.current("live")).toBeUndefined();
  unlinked.native.resolve(localAnswer);
  await unlinked.result;
  const run = ask(simple);
  const { id } = questions.current("live")!;
  link("new");
  for (const idOfLink of ["live", "new"]) {
    expect(questions.current(idOfLink)).toBeUndefined();
    expect(questions.answer(idOfLink, id, { reply: "stale" })).toBeFalse();
  }
  run.native.resolve(localAnswer);
  expect(await run.result).toBe(localAnswer);
});

test("timeout, cancel, steering and interruption win over a late remote submit", async () => {
  const { questions, ask } = session();
  for (const exit of ["timeout", "cancel", "interrupt", "steer"]) {
    const run = ask(simple);
    const { id } = questions.current("live")!;
    if (exit === "timeout") run.native.resolve(localAnswer);
    if (exit === "cancel") run.native.reject(new Error("Cancel"));
    if (exit === "interrupt") run.outer.abort();
    if (exit === "steer") run.steering.abort("user");
    expect(questions.answer("live", id, { reply: "too late" })).toBeFalse();
    if (exit === "steer") run.native.reject(new Error("Steer"));
    if (exit === "timeout") expect(await run.result).toBe(localAnswer);
    else await expect(run.result).rejects.toThrow(exit === "interrupt" ? "Interrupted" : exit === "cancel" ? "Cancel" : "Steer");
    expect(questions.current("live")).toBeUndefined();
  }
});

test("an ask queued behind another tool cannot be answered early", async () => {
  const { questions, ask } = session();
  const gate = Promise.withResolvers<void>();
  const run = ask(simple, "main", gate.promise);
  expect(questions.current("live")).toBeUndefined();
  gate.resolve();
  await gate.promise;
  const { id } = questions.current("live")!;
  expect(questions.answer("live", id, { reply: "answer" })).toBeTrue();
  await run.result;
});
