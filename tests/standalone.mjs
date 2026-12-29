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
  const temporary = await resumed.call('join', { thread: target.id, temporary: true });
  assert.equal(temporary.thread, target.id);
  const later = bridge();
  assert.equal((await later.call('start')).thread, first.thread);
  await later.close();
  assert.deepEqual(await resumed.call('join', { thread: target.id }), { unchanged: true });
  await resumed.close();
  const saved = bridge();
  const savedState = await saved.call('start');
  assert.equal(savedState.thread, target.id);
  assert.equal(savedState.token, temporary.token);
  const oneOff = await saved.call('create', { title: 'Temporary', temporary: true });
  assert.notEqual(oneOff.thread, target.id);
  await saved.close();
  const returning = bridge();
  const other = await returning.call('start');
  assert.equal(other.thread, target.id);
  assert(other.token !== first.token);
  const scoped = JSON.parse(execFileSync(binary, ['snapshot'], {
    ...options, env: { ...env, AGORA_TOKEN: other.token, AGORA_THREAD: other.thread },
  }));
  assert.deepEqual(scoped.threads.map(t => t.id), [target.id]);
  assert.equal((await returning.call('leave')).private, true);
  await returning.close();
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
  const otherNote = cli('--thread', target.id, 'memory', 'save', 'Decision.md', 'shared cache requirements', '--meta', '{"source":"review-72"}');
  const otherFact = cli('--thread', target.id, 'remember', 'cache-size', '64 MB', '--source', 'spec');
  const hidden = cli('create-thread', 'Hidden');
  cli('--thread', hidden.id, 'remember', 'cache-size', 'confidential');
  cli('--thread', target.id, 'memory', 'access', 'allow', hidden.id);
  const reviewer = { token, thread };
  const lookup = (scope, extras = {}) => workspace.call(reviewer, 'memory_search', { query: 'cache', scope, ...extras });
  assert.deepEqual((await lookup('all')).items.map(i => i.id), [ownerNote.id]);
  await workspace.call(reviewer, 'memory_access', { action: 'allow', source: target.id }, 403);
  await workspace.call(reviewer, 'memory_search', { scope: target.id }, 403);
  cli('memory', 'access', 'allow', target.id);
  assert.deepEqual(cli('memory', 'sources').threads.map(t => t.id), [thread, target.id]);
  assert.deepEqual((await workspace.call(reviewer, 'context', {})).facts, []);
  assert.deepEqual((await workspace.call(reviewer, 'search', { query: 'cache' })).facts, []);
  await workspace.call(reviewer, 'memory_get', { id: otherNote.id }, 404);
  await workspace.call(reviewer, 'memory_search', { scope: hidden.id }, 403);
  await workspace.call(reviewer, 'memory_search', { scope: 'all', collection: 'personal' }, 400);
  await workspace.call(reviewer, 'memory_save', { scope: target.id, path: 'bad', kind: 'note', body: 'bad' }, 400);
  await workspace.call(reviewer, 'memory_save', { thread: target.id, path: 'bad', kind: 'note', body: 'bad' }, 403);
  await workspace.call(reviewer, 'memory_save', { id: otherNote.id, expected: 1, path: 'bad', kind: 'note', body: 'bad' }, 404);
  await workspace.call(reviewer, 'history', { scope: target.id }, 400);
  await workspace.call(reviewer, 'history', { thread: target.id }, 403);
  await workspace.call(reviewer, 'memory_get', { scope: 'all', id: otherNote.id }, 400);
  const firstHit = await lookup('all', { brief: true, limit: 1 });
  assert(firstHit.more);
  const remaining = await lookup('all', { brief: true, offset: 1 });
  assert(!remaining.more);
  assert.deepEqual([...firstHit.items, ...remaining.items].map(i => i.id).sort(), [ownerNote.id, otherNote.id, otherFact.id].sort());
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
    tool(10, 'agora_memory_sources', {}),
    tool(11, 'agora_memory_search', { query: 'cache', scope: target.id }),
    tool(12, 'agora_memory_get', { scope: target.id, id: otherNote.id, revision: 1 }),
    tool(13, 'agora_search', { query: 'cache', scope: 'all' }),
  ];
  const replies = execFileSync(binary, ['mcp'], {
    ...options, env: { ...env, AGORA_TOKEN: token },
    input: frames.map(frame => JSON.stringify({ jsonrpc: '2.0', ...frame }) + '\n').join(''),
  }).trim().split('\n').map(line => JSON.parse(line));
  const [claim, finish, trail, archived, note, logged, retry, found, sources, remote, citation, facts] = replies.slice(1).map(({ result }) => {
    assert.equal(result.isError, false);
    return JSON.parse(result.content[0].text);
  });
  assert.equal(note.body, 'warm cache');
  assert.deepEqual(sources.threads.map(t => t.id), [thread, target.id]);
  assert.deepEqual(remote.items.map(i => i.id).sort(), [otherFact.id, otherNote.id].sort());
  assert(remote.items.every(i => i.thread === target.id && i.thread_title === target.title && i.revision === 1));
  assert.equal(remote.items.find(i => i.id === otherNote.id).source, 'review-72');
  assert.equal(citation.body, 'shared cache requirements');
  assert.equal(citation.source, 'review-72');
  assert.deepEqual(facts.facts.map(i => [i.thread, i.source, i.value]), [[target.id, 'spec', '64 MB']]);
  assert.deepEqual(logged, retry);
  assert.deepEqual(found.items.map(i => i.id).sort(), [ownerNote.id, logged.id].sort());
  assert.equal(claim.status, 'claimed');
  assert.equal(finish.status, 'acked');
  assert.deepEqual(trail.messages.map(item => item.id), [id, finish.reply_id]);
  assert.deepEqual(archived.messages.map(item => item.id), [id]);
  await workspace.restart();
  env.AGORA_URL = workspace.url;
  const asReviewer = (...args) => JSON.parse(execFileSync(binary, args, { ...options, env: { ...env, AGORA_TOKEN: token } }));
  assert.equal(asReviewer('memory', 'search', 'cache', '--scope', target.id, '--brief').items.length, 2);
  assert.equal(asReviewer('memory', 'get', otherNote.id, '--scope', target.id, '--revision', '1').thread, target.id);
  assert.equal(asReviewer('search', 'cache', '--scope', 'all').facts[0].id, otherFact.id);
  cli('--thread', target.id, 'memory', 'save', otherNote.path, 'replaced', '--id', otherNote.id, '--expected', '1');
  await workspace.call(reviewer, 'memory_get', { scope: target.id, id: otherNote.id, revision: 1 }, 404);
  cli('memory', 'access', 'remove', target.id);
  await workspace.call(reviewer, 'memory_get', { scope: target.id, id: otherNote.id, revision: 2 }, 403);
  assert.deepEqual((await lookup('all')).items.map(i => i.id).sort(), [ownerNote.id, logged.id].sort());
  assert.deepEqual(asReviewer('search', 'cache', '--scope', 'all').facts, []);
  console.log('passed: default isolation, authorized search, scoped citations, denied writes, non-transitive grants and revocation');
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
