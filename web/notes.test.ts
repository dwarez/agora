import { expect, test } from 'bun:test';
import { excerpt, markdown, readNote, scan } from './src/notes';

test('shares exactly the chosen CRLF lines with no local directory or neighboring text', async () => {
  const file = new File(['secret before\r\nDecision\r\nSource\r\nsecret after\r\n'], 'team.MD');
  Object.defineProperty(file, 'webkitRelativePath', { value: 'vault/private/team.MD' });
  const lines = (await readNote(file))!;
  expect(markdown(file)).toBe(true);
  expect(excerpt(file, lines, 2, 3)).toEqual({ value: 'Decision\nSource', source: 'team.MD:2-3', bytes: 15 });
  for (const [first, last] of [[0, 3], [3, 2], [4, 5], [2.4, 3]]) {
    expect(excerpt(file, lines, first, last).value).toBeUndefined();
  }
});

test('does not silently truncate or broaden a multibyte excerpt', () => {
  const file = new File([], 'note.md');
  const limit = 'é'.repeat(2048);
  expect(excerpt(file, [limit], 1, 1).value).toBe(limit);
  expect(excerpt(file, [limit + 'x'], 1, 1).error).toContain('4097 bytes');
  expect(excerpt(file, ['   '], 1, 1).value).toBeUndefined();
});

test('ignores hidden paths and non-Markdown files, skips binary and malformed UTF-8 input', async () => {
  const hidden = new File(['private'], 'internal.md');
  Object.defineProperty(hidden, 'webkitRelativePath', { value: 'vault/.cache/internal.md' });
  expect([hidden, new File([], '.hidden.md'), new File([], 'note.md.html')].filter(markdown)).toEqual([]);
  const bad = [new File(['test\0test'], 'binary.md'), new File([new Uint8Array([0xff])], 'invalid.md')];
  const page = await scan(bad, 'test').next();
  expect(page.value).toEqual({ skipped: 2, matches: [], more: false });
});

test('paginates literal case-insensitive matches across files without repeating the boundary', async () => {
  const files = [new File(['test.a\n'.repeat(30)], 'first.md'), new File(['testxa\nTEST.A'], 'last.md')];
  const pages = scan(files, 'Test.a');
  const first = (await pages.next()).value!;
  expect(first.matches.at(-1)).toEqual({ index: 0, line: 30, snippet: 'test.a' });
  expect(first.more).toBe(true);
  const last = (await pages.next()).value!;
  expect(last.matches).toEqual([{ index: 1, line: 2, snippet: 'TEST.A' }]);
  expect(last.more).toBe(false);
});
