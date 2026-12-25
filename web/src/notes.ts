export type Match = { index: number; line: number; snippet: string };
export type Results = { matches: Match[]; skipped: number; more: boolean };

export function markdown(file: File) {
  return /\.md$/i.test(file.name) && !(file.webkitRelativePath || file.name).split('/').some(part => part.startsWith('.'));
}

const decoder = new TextDecoder('utf-8', { fatal: true });
export async function readNote(file: File) {
  if (file.size > 4 * 1024 * 1024) return null;
  let content: string;
  try {
    content = decoder.decode(await file.arrayBuffer());
  } catch (error) {
    if (error instanceof DOMException || error instanceof TypeError) return null;
    throw error;
  }
  if (content.includes('\0')) return null;
  const lines = content.split(/\r?\n/);
  if (!lines.at(-1)) lines.pop();
  return lines;
}

export async function* scan(files: File[], input: string): AsyncGenerator<Results> {
  const query = input.trim().toLowerCase();
  let skipped = 0;
  let matches: Match[] = [];
  for (const [index, file] of files.entries()) {
    const lines = await readNote(file);
    if (!lines) {
      skipped++;
      continue;
    }
    for (const [offset, text] of lines.entries()) {
      const pos = text.toLowerCase().indexOf(query);
      if (pos === -1) continue;
      if (matches.length === 30) {
        yield { matches, skipped, more: true };
        matches = [];
      }
      const start = Math.max(0, pos - 50);
      matches.push({ index, line: offset + 1, snippet: text.slice(start, start + 220) });
    }
  }
  yield { matches, skipped, more: false };
}

const utf8 = new TextEncoder();
export function excerpt(file: File, lines: string[], start: number, end: number) {
  if (!Number.isInteger(start) || !Number.isInteger(end) || start < 1 || end < start || end > lines.length) {
    return { error: `Select a range between lines 1 and ${lines.length}.` };
  }
  if (end - start >= 4096) return { error: 'Select fewer lines.' };
  const value = lines.slice(start - 1, end).join('\n').trim();
  if (!value) return { error: 'The selected lines are empty.' };
  const bytes = utf8.encode(value).length;
  if (bytes > 4096) return { error: `Selected ${bytes} bytes. Narrow the excerpt to 4096 bytes.` };
  return { value, bytes, source: `${file.name}:${start}-${end}` };
}
