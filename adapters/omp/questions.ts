import type { AgentToolResult, ExtensionAPI, ExtensionContext } from "@oh-my-pi/pi-coding-agent";

type Option = { label: string; value: string; selected?: boolean; disabled?: boolean };
type Field = {
  name: string;
  label: string;
  type: "radio" | "checkbox" | "select" | "multiple" | "text" | "textarea" | "number" | "boolean";
  options?: Option[];
  value?: string;
  required?: boolean;
  placeholder?: string;
  other?: boolean;
};
export type Question = { id: string; fields: Field[]; intro?: string };
type Data = Record<string, string | number | boolean | string[]>;

// A projection, not an alternative form renderer. Anything we cannot represent
// faithfully (including private controls and validation rules) stays in omp.
class LocalOnly extends Error {}
function support(condition: unknown): asserts condition {
  if (!condition) throw new LocalOnly();
}

function clean(text: unknown): text is string {
  return typeof text === "string" && !/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069\ud800-\udfff]/u.test(text);
}

// HTMLRewriter supplies raw HTML entities, even in attribute values.
const entities: Record<string, string> = {
  amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " ", ndash: "–", mdash: "—",
  hellip: "…", lsquo: "‘", rsquo: "’", ldquo: "“", rdquo: "”", rarr: "→", bull: "•",
};
function decode(raw: string) {
  const value = raw.replace(/&(#x[\da-f]+|#\d+|[a-z][a-z\d]+);/gi, (_, entity: string) => {
    if (entity.startsWith("#")) {
      const code = Number(entity.slice(1).replace(/^x/i, "0x"));
      support(code <= 0x10ffff);
      return String.fromCodePoint(code);
    }
    support(Object.hasOwn(entities, entity));
    return entities[entity];
  });
  support(clean(value));
  return value;
}

interface Tag { tag: string; attrs: Record<string, string>; parts: (Tag | string)[]; wrapsControl?: boolean }
const blocks = /^(p|div|section|article|h[1-6]|ul|ol|li|pre|blockquote|table|thead|tbody|tr|th|td)$/;
const tags = /^(form|fieldset|legend|input|select|option|textarea|label|booldeck|card|br|hr|b|strong|i|em|span|mark|code|kbd|small|s|u)$/;
const attrs = /^(id|for|name|type|value|selected|checked|required|placeholder|disabled|multiple|rows|cols|aria-label|title|yes|no)$/;
const controls = /^(input|select|textarea)$/;
const flat = (text: string) => text.replace(/\s+/g, " ").trim();

function textOf(node: Tag): string {
  return node.parts.map(part => {
    if (typeof part === "string") return part;
    if (controls.test(part.tag)) return "";
    const text = textOf(part);
    return blocks.test(part.tag) || part.tag === "br" ? ` ${text} ` : text;
  }).join("");
}

function parse(html: string) {
  const root: Tag = { tag: "", attrs: {}, parts: [] };
  const stack = [root];
  const labels = new Map<string, string>();
  const ids = new Set<string>();
  new HTMLRewriter().on("*", {
    element(element) {
      const tag = element.tagName;
      support(stack.length <= 32 && (tags.test(tag) || blocks.test(tag)));
      support((tag === "form") === (stack.length === 1));
      if (controls.test(tag) || tag === "booldeck" || tag === "fieldset") {
        support(!stack.some(parent => /^(booldeck|legend|select|table|pre)$/.test(parent.tag)));
        if (tag === "fieldset") support(!stack.some(parent => parent.tag === "fieldset"));
        const label = stack.find(parent => parent.tag === "label");
        if (label) {
          support(controls.test(tag) && !label.wrapsControl);
          label.wrapsControl = true;
        }
      }
      const attributes: Record<string, string> = Object.create(null);
      for (const [key, value] of element.attributes) {
        support(attrs.test(key) && !(key in attributes));
        attributes[key] = decode(value);
      }
      if (tag === "input") support(/^(text|number|radio|checkbox)$/i.test(attributes.type ?? "text"));
      support(!("disabled" in attributes) || tag === "option" ||
        (tag === "input" && /^(radio|checkbox)$/i.test(attributes.type)));
      if (attributes.id) {
        support(!ids.has(attributes.id));
        ids.add(attributes.id);
      }
      const node: Tag = { tag, attrs: attributes, parts: [] };
      stack.at(-1)!.parts.push(node);
      if (!element.canHaveContent) return;
      stack.push(node);
      element.onEndTag(end => {
        support(end.name === tag && stack.pop() === node);
        if (tag === "label" && attributes.for) labels.set(attributes.for, flat(textOf(node)));
      });
    },
  }).onDocument({
    text(chunk) {
      if (chunk.text && (stack.length > 1 || chunk.text.trim())) stack.at(-1)!.parts.push(decode(chunk.text));
    },
  }).transform(html);
  const form = root.parts[0];
  support(stack.length === 1 && root.parts.length === 1 && typeof form !== "string");
  return { form, labels };
}

function option(label: string, value: string, selected: boolean, disabled: boolean): Option {
  const result: Option = { label: label || value, value };
  support(result.label);
  if (disabled) result.disabled = true;
  else if (selected) result.selected = true;
  return result;
}

function project(html: string): Question {
  const { form, labels } = parse(html);
  const fields = new Map<string, Field>();
  const context: string[] = [];
  let caption = "", legend = "", inline = "";
  function flush() {
    const text = flat(inline);
    if (text) context.push(caption = text);
    inline = "";
  }

  function add(name: string, type: Field["type"], label: string): Field {
    support(name?.trim() && !/[\r\n\t]/.test(name) && Buffer.byteLength(name) <= 128);
    support(!(name in Object.prototype) && name !== "prototype" && !fields.has(name) && fields.size < 24);
    const field = { name, type, label: label || caption || legend };
    fields.set(name, field);
    caption = "";
    return field;
  }

  function control(node: Tag, wrapping: string) {
    const { tag, attrs: a } = node;
    const name = a.name;
    const type = tag === "input" ? (a.type ?? "text").toLowerCase() : tag;
    const label = wrapping || labels.get(a.id) || flat(a["aria-label"] ?? a.title ?? "");
    let field: Field;
    if (type === "radio" || type === "checkbox") {
      field = fields.get(name) ?? add(name, type, "");
      support(field.type === type);
      (field.options ??= []).push(option(label || a.value || name, a.value ?? "on", "checked" in a, "disabled" in a));
    } else if (tag === "select") {
      field = add(name, "multiple" in a ? "multiple" : "select", label);
      field.options = [];
      for (const part of node.parts) {
        if (typeof part === "string" && !part.trim()) continue;
        support(typeof part !== "string" && part.tag === "option");
        const text = flat(textOf(part));
        field.options.push(option(text, part.attrs.value ?? text, "selected" in part.attrs, "disabled" in part.attrs));
      }
      if (field.type === "select" && !field.options.some(o => o.selected)) {
        const first = field.options.find(o => !o.disabled);
        if (first) first.selected = true;
      }
    } else {
      support(type === "text" || type === "number" || type === "textarea");
      field = add(name, type, label || name?.replace(/[_-]+/g, " "));
      const value = type === "textarea" ? textOf(node).replace(/^\r?\n/, "") : a.value;
      if (value) field.value = value;
      if (a.placeholder) field.placeholder = a.placeholder;
    }
    if ("required" in a) field.required = true;
  }

  function walk(node: Tag, wrapping = "") {
    const { tag, attrs: a } = node;
    if (controls.test(tag)) {
      flush();
      control(node, wrapping);
      return;
    }
    if (tag === "booldeck") {
      flush();
      for (const card of node.parts) {
        if (typeof card === "string" && !card.trim()) continue;
        support(typeof card !== "string" && card.tag === "card");
        const field = add(card.attrs.name, "boolean", flat(textOf(card)) || card.attrs.name);
        field.options = ["yes", "no"].map((side, i) => ({
          label: flat(card.attrs[side] ?? a[side] ?? "") || (i ? "No" : "Yes"), value: String(!i),
        }));
      }
      return;
    }
    support(tag !== "option" && tag !== "card");
    if (tag === "br") inline += " ";
    if (tag === "label") {
      if (node.wrapsControl) wrapping = flat(textOf(node));
      else if (a.for) return;
    }
    const boundary = blocks.test(tag) || tag === "fieldset" || tag === "hr" || tag === "label";
    if (boundary) flush();
    const start = fields.size;
    if (tag === "fieldset") {
      caption = "";
      const title = node.parts.find(part => typeof part !== "string" && part.tag === "legend");
      if (title && typeof title !== "string") context.push(legend = flat(textOf(title)));
    }
    for (const part of node.parts) {
      if (typeof part === "string") {
        if (!wrapping) inline += part;
      } else if (part.tag !== "legend") walk(part, wrapping);
    }
    if (boundary) flush();
    if (tag === "fieldset") {
      // omp refuses fieldsets with separate one-option radio groups.
      support([...fields.values()].slice(start).filter(f => f.type === "radio" && f.options?.length === 1).length < 2);
      caption = legend = "";
    }
  }
  walk(form);
  flush();
  const question: Question = { id: crypto.randomUUID(), fields: [...fields.values()] };
  support(fields.size);
  const deck = question.fields[0].type === "boolean";
  for (const field of question.fields) {
    support((field.type === "boolean") === deck);
    const options = field.options;
    if (options) {
      support(options.length <= 64 && options.some(o => !o.disabled));
      support(new Set(options.map(o => o.value)).size === options.length);
      if (field.type === "radio" || field.type === "select") support(options.filter(o => o.selected).length <= 1);
      if ((field.type === "radio" || field.type === "checkbox") && options.length > 1 &&
          !options.some(o => /^other\b/i.test(o.label))) field.other = true;
      if (!field.label && options.length === 1) field.label = options[0].label;
    }
    field.label ||= field.name;
  }
  const intro = context.filter(text => text && !question.fields.some(f => f.label === text)).join("\n\n");
  if (intro) question.intro = intro;
  support(Buffer.byteLength(JSON.stringify(question)) <= 24 * 1024);
  return question;
}

function submitted(question: Question, raw: unknown): Data | undefined {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return;
  if (Object.getPrototypeOf(raw) !== Object.prototype && Object.getPrototypeOf(raw) !== null) return;
  if (Object.keys(raw).some(key => !question.fields.some(field => field.name === key))) return;
  const data: Data = Object.create(null);
  for (const { name, type, options, other, required } of question.fields) {
    const value = (raw as Record<string, unknown>)[name];
    if (type === "text" || type === "textarea") {
      if (!clean(value) || (required && !value.trim())) return;
      data[name] = value;
    } else if (type === "number") {
      if (value === undefined && !required) data[name] = "";
      else if (typeof value !== "number" || !Number.isFinite(value)) return;
      else data[name] = value;
    } else if (type === "boolean") {
      if (value === undefined) continue;
      if (typeof value !== "boolean") return;
      data[name] = value;
    } else if (options) {
      const many = type === "multiple" || (type === "checkbox" && options.length > 1);
      if (!many && value === undefined && !required) continue;
      if (many !== Array.isArray(value)) return;
      const choices = Array.isArray(value) ? value : [value];
      if ((required && !choices.length) || choices.length > options.length + 1) return;
      const checked = new Set<string>();
      let typed: string | undefined;
      for (const choice of choices) {
        if (!clean(choice) || checked.has(choice)) return;
        const match = options.find(o => o.value === choice);
        if (match?.disabled) return;
        if (match) checked.add(choice);
        else {
          if (!other || typed || !choice.trim() || options.some(o => o.value === choice.trim())) return;
          typed = choice.trim();
        }
      }
      const values = options.filter(o => checked.has(o.value)).map(o => o.value);
      if (typed) values.push(typed);
      data[name] = many ? values : values[0];
    }
  }
  if (Buffer.byteLength(JSON.stringify(raw)) <= 12 * 1024) return data;
}

function result(question: Question, data: Data) {
  const answers = question.fields.map(({ name, label, options, other }) => {
    const value = data[name];
    const display = (raw: string) => options?.find(o => o.value === raw)?.label ?? (other ? `Other: ${raw}` : raw);
    const answer = value === undefined ? "" : Array.isArray(value) ? value.map(display).join(", ") : display(String(value));
    return { name, question: label, answer };
  });
  const text = `User answers:\n${JSON.stringify(data, null, 2)}`;
  return { content: [{ type: "text" as const, text }], details: { answers } };
}

type Active = (ctx: ExtensionContext) => string | undefined;
type Pending = { question: Question; connection: string; live(): boolean; submit(data: Data): void };

export class RemoteQuestions {
  private active?: Active;
  private pending?: Pending;

  install(pi: ExtensionAPI, active: Active, harness: "omp" | "pi" = "omp") {
    if (this.active) {
      this.active = active;
      return;
    }
    if (harness === "pi") {
      this.active = active;
      this.installPi(pi);
      return;
    }
    if (!pi.getActiveTools().includes("ask")) return;
    // omp can keep source = builtin on a tool overridden by another extension,
    // but reports that extension's filesystem path instead of the builtin path.
    const ask = pi.getAllTools().find(tool => tool.name === "ask" &&
      tool.sourceInfo.source === "builtin" && tool.sourceInfo.path === "<builtin:ask>");
    if (!ask) return;
    pi.registerTool({
      name: ask.name, label: "Ask", description: ask.description, parameters: ask.parameters,
      approval: "read", strict: true,
      execute: async (_id, params, signal, _onUpdate, ctx) => {
        if (!ctx.invokeTool) throw new Error("Native ask is unavailable");
        const args = params as Record<string, unknown>;
        const call = ctx.toolContext?.toolCall;
        const interrupted = () => signal?.aborted || call?.steeringSignal?.reason === "user";
        const connection = ctx.mode === "tui" && ctx.hasUI && ctx.agent.kind === "main" &&
          ctx.toolContext?.hasUI !== false && !interrupted() && this.active?.(ctx);
        if (!connection || typeof args.html !== "string" || args.html.length > 96 * 1024) return ctx.invokeTool(args);
        let question: Question;
        try {
          question = project(args.html);
        } catch (error) {
          if (error instanceof LocalOnly) return ctx.invokeTool(args);
          throw error;
        }

        // The native dialog waits for previous tool calls, including other asks.
        // Never expose a queued question while an earlier prompt is still open.
        const earlier = call?.earlierSettled?.(() => true);
        const dialog = new AbortController();
        const local = ctx.invokeTool(args, { signal: signal ? AbortSignal.any([signal, dialog.signal]) : dialog.signal });
        const remote = Promise.withResolvers<AgentToolResult<unknown>>();
        const pending: Pending = {
          question, connection,
          live: () => !interrupted() && Bun.peek.status(local) === "pending" && this.active?.(ctx) === connection,
          submit(data) {
            remote.resolve(result(question, data));
            dialog.abort();
          },
        };
        const open = () => { if (!this.pending && pending.live()) this.pending = pending; };
        if (earlier) void earlier.then(open);
        else open();
        try {
          return await Promise.race([local, remote.promise]);
        } finally {
          if (this.pending === pending) this.pending = undefined;
        }
      },
    });
    this.active = active;
  }

  private installPi(pi: ExtensionAPI) {
    const z = pi.zod;
    pi.registerTool({
      name: "agora_ask", label: "Ask", approval: "read",
      description: "Ask the user a question in the terminal or their paired browser. Omit choices for text input. Never request secrets or tool approvals.",
      parameters: z.object({
        question: z.string().min(1).max(1024),
        choices: z.array(z.string().min(1).max(200)).min(2).max(16).optional(),
      }),
      execute: async (_id, {question: label, choices}, signal, _update, ctx) => {
        signal?.throwIfAborted();
        const connection = this.active?.(ctx);
        if (!connection || !ctx.hasUI || this.pending) throw new Error("No available Agora dialog");
        if (!clean(label) || !label.trim() || choices?.some(s => !clean(s) || !s.trim()) ||
            (choices && new Set(choices).size !== choices.length)) throw new Error("Invalid question or choices");
        const question: Question = {id:crypto.randomUUID(), fields:[{
          name:"answer", label, type:choices ? "radio" : "text", required:true,
          options:choices?.map(value => ({label:value, value})),
        }]};
        const dialog = new AbortController();
        const options = {signal:signal ? AbortSignal.any([signal, dialog.signal]) : dialog.signal};
        const remote = Promise.withResolvers<Data>();
        const pending: Pending = {
          question, connection,
          live: () => !options.signal.aborted && this.active?.(ctx) === connection,
          submit: remote.resolve,
        };
        this.pending = pending;
        try {
          const local = choices ? ctx.ui.select(label, choices, options) : ctx.ui.input(label, undefined, options);
          const data = await Promise.race([remote.promise, local.then(answer => submitted(question, {answer}))]);
          if (!data || !pending.live()) throw new Error("Question cancelled");
          return result(question, data);
        } finally {
          if (this.pending === pending) this.pending = undefined;
          dialog.abort();
        }
      },
    });
  }

  current(connection: string): Question | undefined {
    const pending = this.pending;
    if (pending?.connection === connection && pending.live()) return pending.question;
  }

  answer(connection: string, id: string, data: unknown): boolean {
    const pending = this.pending;
    if (!pending || pending.question.id !== id || !this.current(connection)) return false;
    const values = submitted(pending.question, data);
    if (!values) return false;
    this.pending = undefined;
    pending.submit(values);
    return true;
  }
}
