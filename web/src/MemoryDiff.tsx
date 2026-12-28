import { memo } from 'react';
import type { MemoryDocument } from './api';

type Content = Pick<MemoryDocument, 'path' | 'body' | 'meta'>;

function change(before: string, after: string) {
  const limit = Math.min(before.length, after.length);
  let start = 0;
  while (start < limit && before[start] === after[start]) start++;
  while (start && before[start - 1] !== '\n') start--;
  let end = 0;
  while (end < limit - start && before[before.length - end - 1] === after[after.length - end - 1]) end++;
  while (end && ((end < before.length && before[before.length - end - 1] !== '\n') ||
    (end < after.length && after[after.length - end - 1] !== '\n'))) end--;
  return [before.slice(start, before.length - end), after.slice(start, after.length - end)];
}

export const MemoryDiff = memo(function MemoryDiff({ before, after, from, to }: {
  before: Content; after: Content; from: string; to: string;
}) {
  const lines: [string, string | undefined, string | undefined][] = [];
  if (before.path !== after.path) lines.push(['Path', before.path, after.path]);
  for (const key of new Set([...Object.keys(before.meta), ...Object.keys(after.meta)])) {
    const left = JSON.stringify(before.meta[key]);
    const right = JSON.stringify(after.meta[key]);
    if (left !== right) lines.push([key, left, right]);
  }
  if (before.body !== after.body) {
    const [left, right] = change(before.body, after.body);
    lines.push(['Body, changed lines', left, right]);
  }
  return <section className="stack" aria-label="Compare changes">
    <h2>{from} → {to}</h2>
    {!lines.length && <p>Identical text and metadata.</p>}
    {lines.map(([label, left, right]) => <div key={label}>
      <p>{label}</p>
      <div className="fields">
        <pre className="danger" aria-label={from}>{left || '(empty)'}</pre>
        <pre className="success" aria-label={to}>{right || '(empty)'}</pre>
      </div>
    </div>)}
  </section>;
});
