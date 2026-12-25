import type { Client, Entry } from './api';

export const pageSize = 200;

export function nextPage(page: Entry[]) {
  return page.length === pageSize ? page.at(-1)?.seq : undefined;
}

export function localDay(day: string) {
  if (!day) return {};
  const start = new Date(`${day}T00:00`);
  const end = new Date(start);
  end.setDate(end.getDate() + 1);
  end.setHours(0, 0, 0, 0);
  return { day_start: start.getTime(), day_end: end.getTime() };
}

export type Selection = {
  api: Client;
  filters: { thread?: string; query?: string; actor?: string; category?: string; day_start?: number; day_end?: number };
  pages: Entry[][];
  titles: Map<string, string>;
  summary: string;
};

export function shareable(entry: Entry) {
  return !entry.kind.startsWith('trace.') && entry.kind !== 'message.direct'
    && !(entry.kind === 'message.acked' && entry.detail === 'Private message');
}

function literal(text: string) {
  return `    ${text.replace(/\r\n|[\r\n\u2028\u2029]/g, '\n    ')}`;
}

export async function handoff({ api, filters, pages, titles, summary }: Selection, signal: AbortSignal) {
  const through = pages[0][0].seq;
  const parts = [''];
  let count = 0;
  function append(page: Entry[]) {
    let body = '';
    for (const entry of page) {
      if (!shareable(entry)) continue;
      const thread = filters.thread ? '' : `Thread: ${titles.get(entry.thread) ?? entry.thread} (${entry.thread})\n`;
      const metadata = `${new Date(entry.created_at).toISOString()}, ${entry.kind}, ${entry.actor_name} (${entry.actor})`;
      body += `\n## Event #${entry.seq}\n\n${literal(`${thread}${metadata}\n${entry.detail}`)}\n`;
      count++;
    }
    parts.push(body);
  }
  for (const page of pages) append(page);
  let before = nextPage(pages.at(-1)!);
  while (before !== undefined) {
    const { events } = await api.read('journal', { ...filters, before, limit: pageSize }, signal);
    append(events);
    before = nextPage(events);
  }
  parts[0] = `# Agora journal handoff\n\nThrough event #${through} (inclusive), ${count} ${count === 1 ? 'entry' : 'entries'}, newest first, UTC timestamps\n\n${literal(summary)}\n\nDirect deliveries and trace activity omitted. Public excerpts can contain sensitive text.\n`;
  const file = new Blob(parts, { type: 'text/markdown;charset=utf-8' });
  return { file, count };
}
