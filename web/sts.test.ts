import { createHash } from 'node:crypto';
import { expect, test } from 'bun:test';
import { prepareExport, textTurns } from './src/sts';

const rows = [
  { type: 'session', id: 'private-id', name: 'private-title', harness: 'private-harness' },
  { type: 'message', message: { role: 'system', content: 'private-instructions' } },
  { type: 'message', message: { role: 'user', content: 'question with private-context' } },
  { type: 'message', message: { role: 'assistant', content: '', toolCalls: [{ id: 'private-call' }] } },
  { type: 'message', message: { role: 'tool', content: 'private-result' } },
  { type: 'message', message: { role: 'assistant', model: 'private-model', content: 'sì', reasoningContent: 'private-field', timestamp: 100 } },
  { type: 'message', message: { role: 'user', content: 'private-unselected' } },
].map(item => JSON.stringify(item));

test('export preserves order, includes only approved text and hashes the actual JSONL bytes', async () => {
  const turns = textTurns(rows);
  expect(turns.map(turn => turn.number)).toEqual([2, 5, 6]);
  const selected = new Map([[5, 'sì'], [2, 'question\nwith a "quote"']]);
  const draft = await prepareExport(turns, selected);
  expect(draft.jsonl).not.toContain('private');
  const [header, ...records] = draft.jsonl.trimEnd().split('\n').map(line => JSON.parse(line));
  expect(header).toEqual({ type: 'session', harness: 'agora', id: expect.any(String) });
  expect(records).toEqual([
    { type: 'message', message: { role: 'user', content: selected.get(2) } },
    { type: 'message', message: { role: 'assistant', content: 'sì' } },
  ]);
  expect(createHash('sha256').update(draft.jsonl).digest('hex')).toBe(draft.digest);
  expect(draft.size).toBe(Buffer.byteLength(draft.jsonl));
  expect(turns[0].content).toContain('private-context');
});

test('no implicit full export for an empty selection or a blank edit', async () => {
  await expect(prepareExport(textTurns(rows), new Map())).rejects.toThrow('Select at least one');
  await expect(prepareExport(textTurns(rows), new Map([[2, '  ']]))).rejects.toThrow('Deselect empty');
});
