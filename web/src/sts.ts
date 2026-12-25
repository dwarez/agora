export type Turn = { role: 'user' | 'assistant'; content: string; number: number };
export type Draft = { jsonl: string; digest: string; filename: string; size: number };

export function textTurns(rows: string[]) {
  const turns: Turn[] = [];
  for (let i = 1; i < rows.length; i++) {
    const { role, content } = JSON.parse(rows[i]).message;
    if ((role === 'user' || role === 'assistant') && content.trim()) {
      turns.push({ role, content, number: i });
    }
  }
  return turns;
}

export async function prepareExport(turns: Turn[], selected: ReadonlyMap<number, string>): Promise<Draft> {
  const id = crypto.randomUUID();
  const rows = [JSON.stringify({ type: 'session', id, harness: 'agora' })];
  for (const { role, number } of turns) {
    const content = selected.get(number);
    if (content === undefined) continue;
    if (!content.trim()) throw new Error('Deselect empty messages or add the redacted text.');
    rows.push(JSON.stringify({ type: 'message', message: { role, content } }));
  }
  if (rows.length === 1) throw new Error('Select at least one message to export.');
  const jsonl = rows.join('\n') + '\n';
  const bytes = new TextEncoder().encode(jsonl);
  if (bytes.length > 8 * 1024 * 1024) throw new Error('Select fewer messages. STS files cannot exceed 8 MiB in Agora.');
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  const digest = Array.from(hash, byte => byte.toString(16).padStart(2, '0')).join('');
  return { jsonl, digest, filename: `agora-${id}.jsonl`, size: bytes.length };
}
