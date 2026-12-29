import assert from 'node:assert/strict';
import { once } from 'node:events';
import { service } from './service.mjs';

const server = await service(process.argv[2]);
const { call, owner } = server;
const wait = (socket, name) => once(socket, name, { signal: AbortSignal.timeout(5000) });
async function connect(actor) {
  const socket = new WebSocket(server.url.replace('http:', 'ws:') + '/ws');
  await wait(socket, 'open');
  socket.send(JSON.stringify({ token: actor.token, inbox: true }));
  return socket;
}
async function next(socket) {
  const [event] = await wait(socket, 'message');
  return JSON.parse(event.data);
}
try {
  const { id: thread } = await call(owner, 'create_thread', { title: 'Release' });
  const { id: other } = await call(owner, 'create_thread', { title: 'SDK' });
  const enroll = thread => call(owner, 'enroll', { thread, name: 'Reviewer', topics: [] });
  const a = await enroll(thread), b = await enroll(other);
  const agent = await connect(a);
  assert.equal(await Promise.race([wait(agent, 'close').then(() => 'closed'), next(agent).then(() => 'leaked')]), 'closed');
  const socket = await connect(owner);
  const empty = { threads: [], blocked: null };
  assert.deepEqual(await next(socket), empty);
  const send = actor => call(actor, 'send', { kind: 'direct', topic: 'private', to: 'owner', body: 'Private findings' });
  async function change(action) {
    const update = next(socket);
    const result = await action();
    return [await update, result];
  }
  const [first, message] = await change(() => send(a));
  const release = { id: thread, title: 'Release', count: 1, latest: first.threads[0].latest };
  assert(release.latest > 0);
  assert.deepEqual(first, { ...empty, threads: [release] });
  const [both, second] = await change(() => send(b));
  const sdk = { id: other, title: 'SDK', count: 1, latest: both.threads[0].latest };
  assert(sdk.latest > release.latest);
  assert.deepEqual(both.threads, [sdk, release]);
  const [more, third] = await change(() => send(a));
  assert(more.threads[0].latest > sdk.latest);
  assert.deepEqual(more.threads, [{ ...release, count: 2, latest: more.threads[0].latest }, sdk]);
  const ack = (thread, { id }) => change(() => call(owner, 'ack', { thread, id }));
  assert.deepEqual((await ack(thread, third))[0], both);
  await ack(other, second);
  assert.deepEqual((await ack(thread, message))[0], empty);
  const [paused] = await change(() => call(owner, 'pause_all'));
  assert.equal(paused.blocked, 'Workspace paused');
  const { revision: expected } = await call(owner, 'workspace');
  const [resumed] = await change(() => call(owner, 'resume_all', { expected }));
  assert.deepEqual(resumed, empty);
  socket.close();
  console.log('passed: owner-only stream, metadata privacy, multi-thread delivery, acknowledgments, pause and recovery');
} finally {
  await server.close();
}
