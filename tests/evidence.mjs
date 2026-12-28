import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { service } from './service.mjs';

const [, , binary, reader, file] = process.argv;
assert(file, 'Usage: node tests/evidence.mjs BINARY READER MANIFEST');
const input = await readFile(file);
const { docs, foreign, cases } = JSON.parse(input);
const sha256 = createHash('sha256').update(input).digest('hex');
const workspace = await service(binary);
try {
  const owner = workspace.owner;
  const thread = (await workspace.call(owner, 'create_thread', { title: 'Field' })).id;
  const outside = (await workspace.call(owner, 'create_thread', { title: 'Elsewhere' })).id;
  const agent = await workspace.call(owner, 'enroll', { thread, name: 'Reader', topics: [] });
  const env = { HOME: workspace.home, PATH: '', AGORA_HOME: workspace.home, AGORA_URL: workspace.url,
    AGORA_THREAD: thread, AGORA_TOKEN: agent.token };
  const heads = new Map();
  for (const { path, body, previous } of docs) {
    const save = data => workspace.call(owner, 'memory_save', { thread, path, kind: 'note', ...data });
    const old = previous && await save({ body: previous });
    const item = await save({ body, ...(old && { id: old.id, expected: old.revision }) });
    assert(!heads.has(path));
    heads.set(path, { ...item, body });
  }
  for (const { path, body } of foreign) {
    await workspace.call(owner, 'memory_save', { thread: outside, path, body, kind: 'note' });
    await workspace.call(owner, 'memory_save', { path, body, kind: 'note' });
  }
  let hits = 0, missing = 0, empty = 0, abstained = 0, tokens = 0, outputBytes = 0;
  const times = [], failures = [];
  for (const [index, { query, answer, path }] of cases.entries()) {
    if (answer === null) { missing++; assert.equal(path, null); }
    else assert(answer && heads.get(path).body.includes(answer));
    const start = performance.now();
    const output = execFileSync(resolve(binary), ['memory', 'ask', query, '--reader', resolve(reader)], {
      cwd: workspace.home, env, timeout: 20000, encoding: 'utf8',
    });
    times.push(performance.now() - start);
    outputBytes += Buffer.byteLength(output);
    const result = JSON.parse(output);
    tokens += result.reader_tokens;
    assert.equal(result.items.length, result.abstained ? 0 : 1);
    const [item] = result.items;
    if (!item) {
      abstained++;
      if (answer === null) empty++;
      else failures.push([index, 'miss']);
      continue;
    }
    const source = heads.get(item.path);
    assert(source && source.id === item.id && source.revision === item.revision, `Unknown, foreign or obsolete citation at ${index}`);
    assert(source.body.includes(item.snippet.replace(/^ … | … $/g, '')), `Unverifiable quote at ${index}`);
    if (answer && path === item.path && item.snippet.includes(answer)) hits++;
    else failures.push([index, answer === null ? 'false positive' : 'wrong passage']);
  }
  times.sort((a, b) => a - b);
  const percentile = p => Math.round(times[Math.ceil(times.length * p) - 1]);
  console.log(JSON.stringify({ sha256, answerable: cases.length - missing, hits, missing, empty, abstained,
    tokens, outputBytes, p50ms: percentile(.5), p95ms: percentile(.95), failures }));
} finally {
  await workspace.close();
}
