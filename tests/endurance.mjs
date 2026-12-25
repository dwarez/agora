import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

const [, , binary, minutes = '0'] = process.argv;
assert(binary && /^\d+$/.test(minutes) && Number(minutes) <= 1440,
  'Usage: node tests/endurance.mjs PATH_TO_AGORA [minutes, 0 to 1440]');
const duration = Number(minutes) * 60_000;
const rounds = duration ? duration / 10_000 : 3;
const home = await mkdtemp(join(tmpdir(), 'agora-test-'));
const stats = { rounds: 0, restarts: 0, settledMicros: 0, requests: 0 };
let daemon, url, owner;

async function start() {
  daemon = spawn(binary, ['serve', '--port', '0', '--home', home], {
    env: { HOME: home }, stdio: ['ignore', 'ignore', 'pipe'],
  });
  const lines = createInterface({ input: daemon.stderr });
  const [banner] = await once(lines, 'line', { signal: AbortSignal.timeout(10000) });
  const match = /^Agora listening on (http:\/\/127\.0\.0\.1:\d+)$/.exec(banner);
  assert(match, 'Expected a private loopback service');
  url = match[1];
  owner = { token: (await readFile(join(home, 'owner.token'), 'utf8')).trim() };
}

async function stop() {
  if (!daemon?.pid || daemon.exitCode !== null || daemon.signalCode) return;
  const done = once(daemon, 'exit');
  daemon.kill('SIGKILL');
  await done;
}

async function call(actor, op, args = {}, expected = 200) {
  const response = await fetch(`${url}/api/${op}`, {
    method: 'POST', signal: AbortSignal.timeout(10000),
    headers: { authorization: `Bearer ${actor.token}`, 'content-type': 'application/json' },
    body: JSON.stringify({ thread: actor.thread, nonce: crypto.randomUUID(), ...args }),
  });
  stats.requests++;
  const result = await response.json();
  assert([expected].flat().includes(response.status), `${op}: ${response.status} ${result.error ?? ''}`);
  return result;
}

async function compete(participants, op, args) {
  const replies = await Promise.all(participants.map(a =>
    call(a, op, { ...args, connection: a.connection }, [200, 409])));
  const winner = replies.findIndex(r => !r.error);
  assert.equal(replies.filter(r => !r.error).length, 1);
  return [participants[winner], replies[winner]];
}

async function attach(agent) {
  const { connection } = await call(agent, 'register', { session: crypto.randomUUID(), harness: 'qa' });
  agent.connection = connection;
}

const started = performance.now();
try {
  await start();
  const policy = { limit_micros: 100 * rounds, max_actions: rounds, max_parallel: 1,
    expires_at: Date.now() + duration + 120000 };
  await call(owner, 'workspace_budget', policy);
  const teams = [];
  for (const title of ['Release', 'Review']) {
    const { id: thread } = await call(owner, 'create_thread', { title });
    await call(owner, 'budget', { thread, ...policy });
    const members = await Promise.all(['One', 'Two'].map(name =>
      call(owner, 'enroll', { thread, name, topics: ['check.#'] })));
    teams.push(members);
  }
  const agents = teams.flat();
  await Promise.all(agents.map(attach));
  for (let n = 0; n < rounds; n++) {
    const team = teams[n % 2];
    const { thread } = team[0];
    await Promise.all(agents.map(a => call(a, 'heartbeat', { connection: a.connection })));
    const waits = team.map(a => call(a, 'inbox', { kind: 'request', connection: a.connection, wait_seconds: 4 }));
    const task = { thread, kind: 'request', topic: 'check.release', body: `Review ${n}`, nonce: crypto.randomUUID() };
    const { id } = await call(owner, 'send', task);
    assert.equal((await call(owner, 'send', task)).id, id);
    for (const page of await Promise.all(waits)) assert.deepEqual(page.messages.map(m => m.id), [id]);
    const [worker, claim] = await compete(team, 'claim', { id });
    const [payer, hold] = await compete(teams.map(t => t[0]), 'reserve', { amount_micros: 100, label: 'Synthetic' });
    if (n % 30 === 1) {
      await stop();
      await start();
      stats.restarts++;
      assert.equal((await call(owner, 'workspace')).budget.reserved_micros, 100);
      assert.equal((await call(owner, 'message', { thread, id })).message.status, 'uncertain');
      await call(worker, 'finish', { connection: worker.connection, id, body: 'Stale' }, 409);
      await Promise.all(agents.map(attach));
      await call(owner, 'resolve', { thread, id, attempt: claim.attempt, action: 'requeue' });
      await call(worker, 'claim', { id, connection: worker.connection });
    }
    const completion = { id, body: `Private result ${n}`, connection: worker.connection, nonce: crypto.randomUUID() };
    const receipt = await call(worker, 'finish', completion);
    assert.deepEqual(await call(worker, 'finish', completion), receipt);
    const observer = team.find(a => a !== worker);
    assert.deepEqual((await call(observer, 'message', { id })).replies, []);
    const inbox = await call(owner, 'inbox', { thread, reply_to: id });
    assert.deepEqual(inbox.messages.map(m => m.id), [receipt.reply_id]);
    await call(owner, 'ack', { thread, id: receipt.reply_id });
    const actual = n % 37;
    await call(owner, 'settle', { thread: payer.thread, id: hold.id, actual_micros: actual });
    stats.settledMicros += actual;
    stats.rounds++;
    const state = await call(owner, 'workspace');
    assert.equal(state.budget.actions, stats.rounds);
    assert.equal(state.budget.spent_micros, stats.settledMicros);
    assert.equal(state.active, 0);
    if (stats.rounds % 120 === 0) console.log('checkpoint', stats);
    if (duration) await delay(Math.max(0, started + stats.rounds * 10000 - performance.now()));
  }
  await call(agents[0], 'reserve', { amount_micros: 1, label: 'At cap' }, 409);
  await Promise.all(agents.map(a => call(a, 'disconnect', { connection: a.connection })));
  for (const [member] of teams) assert.deepEqual((await call(member, 'queue')).requests, []);
  console.log('passed', JSON.stringify({ ...stats, elapsedMs: Math.round(performance.now() - started) }));
} finally {
  await stop();
  await rm(home, { recursive: true, force: true });
}
