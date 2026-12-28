import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { resolve } from 'node:path';
import { service } from './service.mjs';

assert(process.argv[2], 'Usage: node tests/standalone.mjs PATH_TO_AGORA');
const binary = resolve(process.argv[2]);
const workspace = await service(binary);
try {
  const env = { HOME: workspace.home, PATH: '', AGORA_HOME: workspace.home, AGORA_URL: workspace.url };
  const options = { env, cwd: workspace.home, timeout: 10000, encoding: 'utf8' };
  const cli = (...args) => JSON.parse(execFileSync(binary, args, options));
  const bridge = () => {
    const child = spawn(binary, ['omp-bridge'], { env, cwd: workspace.home, timeout: 10000 });
    const exit = once(child, 'exit');
    const replies = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
    return {
      async call(op, options) {
        child.stdin.write(JSON.stringify({ op, ...options }) + '\n');
        const result = JSON.parse((await replies.next()).value);
        assert(!result.error, result.error);
        return result;
      },
      async close() {
        child.stdin.end();
        assert.equal((await exit)[0], 0);
      },
    };
  };
  const initial = bridge();
  const idle = await initial.call('start');
  assert.equal(idle.private, true);
  assert.deepEqual(cli('snapshot').omp_presence, [idle.name]);
  assert.deepEqual(cli('snapshot').threads, []);
  const first = await initial.call('create', { title: 'Linked' });
  assert.deepEqual(cli('snapshot').omp_presence, []);
  const simultaneous = bridge();
  const second = await simultaneous.call('start');
  assert.equal(first.thread, second.thread);
  assert(first.name !== second.name);
  await simultaneous.close();
  await initial.close();
  const resumed = bridge();
  const linked = await resumed.call('start');
  assert(linked.token === first.token);
  const target = cli('create-thread', 'Separate');
  const other = await resumed.call('join', { thread: target.id });
  assert.equal(other.thread, target.id);
  assert(other.token !== first.token);
  const scoped = JSON.parse(execFileSync(binary, ['snapshot'], {
    ...options, env: { ...env, AGORA_TOKEN: other.token, AGORA_THREAD: other.thread },
  }));
  assert.deepEqual(scoped.threads.map(t => t.id), [target.id]);
  assert.equal((await resumed.call('leave')).private, true);
  await resumed.close();
  const forgotten = bridge();
  assert.equal((await forgotten.call('start')).private, true);
  await forgotten.close();
  assert.deepEqual(cli('snapshot').omp_presence, []);
  console.log('passed: private presence, project reuse, concurrent sessions, switching, scoped identity and unlink');
  const { id: thread } = cli('create-thread', 'Release');
  env.AGORA_THREAD = thread;
  const { token } = cli('enroll', 'Reviewer', '--topic', 'review.#');
  const { id } = cli('send', 'review.client', 'Check the client', '--request');
  const tool = (id, name, args) => ({ id, method: 'tools/call', params: { name, arguments: args } });
  const ownerNote = cli('memory', 'save', 'Decision.md', 'warm cache', '--kind', 'decision');
  const frames = [
    { id: 1, method: 'initialize', params: { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 'review', version: '1' } } },
    { method: 'notifications/initialized' },
    tool(2, 'agora_claim', { id }),
    tool(3, 'agora_finish', { id, body: 'Ready to try' }),
    tool(4, 'agora_trail', { id }),
    tool(5, 'agora_history', { archived: true }),
    tool(6, 'agora_memory_get', { id: ownerNote.id }),
    tool(7, 'agora_memory_log', { body: 'Cache checked', day: '2026-12-25', nonce: 'checked' }),
    tool(8, 'agora_memory_log', { body: 'Cache checked', day: '2026-12-25', nonce: 'checked' }),
    tool(9, 'agora_memory_search', { query: 'cache' }),
  ];
  const replies = execFileSync(binary, ['mcp'], {
    ...options, env: { ...env, AGORA_TOKEN: token },
    input: frames.map(frame => JSON.stringify({ jsonrpc: '2.0', ...frame }) + '\n').join(''),
  }).trim().split('\n').map(line => JSON.parse(line));
  const [claim, finish, trail, archived, note, logged, retry, found] = replies.slice(1).map(({ result }) => {
    assert.equal(result.isError, false);
    return JSON.parse(result.content[0].text);
  });
  assert.equal(note.body, 'warm cache');
  assert.deepEqual(logged, retry);
  assert.deepEqual(found.items.map(i => i.id).sort(), [ownerNote.id, logged.id].sort());
  assert.equal(claim.status, 'claimed');
  assert.equal(finish.status, 'acked');
  assert.deepEqual(trail.messages.map(item => item.id), [id, finish.reply_id]);
  assert.deepEqual(archived.messages.map(item => item.id), [id]);
  await workspace.restart();
  env.AGORA_URL = workspace.url;
  const day = cli('memory', 'get', logged.id);
  assert.equal(day.revision, 1);
  assert.match(day.body, /Cache checked/);
  const inbox = cli('inbox', '--reply-to', id);
  assert.deepEqual(inbox.messages.map(m => [m.id, m.body]), [[finish.reply_id, 'Ready to try']]);
  assert.deepEqual(cli('queue').requests, []);
  assert.deepEqual(cli('history', '--archived').messages, []);
  cli('ack', finish.reply_id);
  await workspace.restart();
  env.AGORA_URL = workspace.url;
  assert.deepEqual(cli('inbox').messages, []);
  assert.deepEqual(cli('history', '--archived', '--query', 'ready').messages.map(m => m.id), [finish.reply_id]);
  const report = cli('trail', finish.reply_id, '--summary');
  assert.equal(report.requests, 1);
  assert.equal(report.acknowledged_with_visible_reply, 1);
  assert.equal(report.dates_utc, 1);
  assert(!JSON.stringify(report).includes('Ready to try'));
  console.log('passed: standalone owner CLI, enrolled MCP, claim, private finish, work trail, per-user archive and restart');
} finally {
  await workspace.close();
}
