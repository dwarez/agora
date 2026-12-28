import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync, truncateSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

assert.equal(process.argv.length, 5, 'Usage: node tests/recovery.mjs SCHEMA_8_AGORA CURRENT_AGORA AGE_BIN_DIR');
const [previous, current, ageDir] = process.argv.slice(2).map(path => resolve(path));
const root = mkdtempSync(join(tmpdir(), 'agora-recovery-'));
const source = join(root, 'original');
const effects = join(root, 'published');
const env = { HOME: root, TMPDIR: root, PATH: ageDir, AGORA_HOME: source, AGORA_URL: 'http://127.0.0.1:0' };
let binary = previous, daemon;

// Keep credentials in child environments, including on failures. Only the CLI reads owner credentials.
function run(program, args, extra) {
  const result = spawnSync(program, args, {
    cwd: root, env: { ...env, ...extra }, encoding: 'utf8', timeout: 10000, killSignal: 'SIGKILL',
  });
  if (result.error) throw result.error;
  return result;
}

function output(program, args, extra) {
  const { status, stderr, stdout } = run(program, args, extra);
  assert.equal(status, 0, `${args[0]}: ${stderr}`);
  return stdout.trim();
}

const as = (actor, ...args) => JSON.parse(output(binary, args, actor));
const cli = (...args) => as({}, ...args);
function reject(actor, pattern, ...args) {
  const { status, stdout, stderr } = run(binary, args, actor);
  assert.equal(status, 1, `${args[0]} should have failed`);
  assert.equal(stdout, '');
  assert.match(stderr, pattern);
}

async function start(home) {
  env.AGORA_HOME = home;
  daemon = spawn(binary, ['serve', '--port', '0'], { cwd: root, env, stdio: ['ignore', 'ignore', 'pipe'] });
  const lines = createInterface({ input: daemon.stderr });
  const [banner] = await Promise.race([
    once(lines, 'line', { signal: AbortSignal.timeout(10000) }),
    once(daemon, 'exit').then(() => { throw new Error('Agora exited before startup'); }),
  ]);
  const match = /^Agora listening on (http:\/\/127\.0\.0\.1:\d+)$/.exec(banner);
  assert(match, 'Expected a private loopback service');
  env.AGORA_URL = match[1];
}

async function stop() {
  if (!daemon?.pid || daemon.exitCode !== null || daemon.signalCode) return;
  const done = once(daemon, 'exit', { signal: AbortSignal.timeout(10000) });
  daemon.kill('SIGKILL');
  await done;
}

function enroll() {
  const { id, token } = cli('enroll', 'Reviewer', '--topic', 'review.#');
  return { id, actor: { AGORA_TOKEN: token } };
}

function connect(actor) {
  actor.AGORA_CONNECTION = as(actor, 'register').connection;
}

// A real effect outside either home. Deliberately no consumer deduplication: any replay is observable.
function publish(actor) {
  for (const { id } of as(actor, 'inbox', '--topic', 'review.publish').messages) {
    assert.equal(as(actor, 'claim', id).status, 'claimed');
    appendFileSync(effects, `${id}\n`);
  }
}

function interrupt(recipient) {
  // Stop the actual snapshot process when real age finishes the payload, before the manifest.
  writeFileSync(join(root, 'age'), `#!/bin/sh
parent=$PPID
"$REAL_AGE" "$@" || exit 1
kill -KILL "$parent"
`, { mode: 0o700 });
  const result = run(binary, ['archive', 'snapshot', 'interrupted', '--recipient', recipient],
    { PATH: root, REAL_AGE: join(ageDir, 'age') });
  assert.equal(result.signal, 'SIGKILL');
  assert(!existsSync(join(root, 'interrupted')), 'Interrupted generation was published');
}

try {
  const versions = [previous, current, join(ageDir, 'age')].map(path => output(path, ['--version']));
  const keygen = join(ageDir, 'age-keygen');
  output(keygen, ['-o', 'identity']);
  const recipient = output(keygen, ['-y', 'identity']);
  const identity = ['--identity', 'identity'];
  const save = name => output(binary, ['archive', 'snapshot', name, '--recipient', recipient]);
  const verify = name => cli('archive', 'verify', name, ...identity);

  await start(source);
  env.AGORA_THREAD = cli('create-thread', 'Release').id;
  const reviewer = enroll();
  const retired = cli('enroll', 'Former');
  cli('revoke', retired.id);
  connect(reviewer.actor);
  const limits = ['--limit-micros', '1000000', '--max-actions', '10', '--max-parallel', '1',
    '--expires-at', String(Date.now() + 600000)];
  cli('budget', '--workspace', ...limits);
  cli('budget', ...limits);
  const initial = cli('remember', 'build.status', 'Ready', '--source', 'CI run 41');
  const correction = cli('remember', 'build.status', 'ARM failed', '--expected', '1', '--source', 'CI run 42');
  function privateReply(body) {
    const { id } = cli('send', 'review.check', 'Check build', '--request');
    as(reviewer.actor, 'claim', id);
    const { reply_id } = as(reviewer.actor, 'finish', id, body);
    return [reply_id, id, 'direct', body];
  }
  const archived = privateReply('Internal release notes');
  cli('ack', archived[0]);
  const pending = privateReply('Private review findings');
  const paid = as(reviewer.actor, 'reserve', '50000', 'Build');
  cli('settle', paid.id, '32000');
  const rules = cli('rule', 'build.ready', 'review.next');
  const event = cli('send', 'build.ready', 'Awaiting review');
  const [queued] = cli('queue').requests;
  assert.equal(cli('message', queued.id).message.reply_to, event.id);
  const job = cli('send', 'review.publish', 'Publish to local ledger', '--request');
  const held = as(reviewer.actor, 'reserve', '79000', 'Publish');
  publish(reviewer.actor);
  // The unresolved hold occupies the only slot, so a real local job cannot run before backup.
  cli('worker', 'on');
  const local = cli('send', 'agora.lookup', 'build.status', '--request');

  function checkState(stage) {
    const live = stage === 'live', restored = stage === 'restored';
    const snapshot = cli('snapshot');
    const workspace = cli('workspace');
    assert.equal(workspace.active, 1);
    assert.equal(workspace.paused, restored);
    for (const budget of [snapshot.budget, workspace.budget]) {
      assert.deepEqual([budget.spent_micros, budget.reserved_micros, budget.actions, budget.paused],
        [32000, 79000, 3, restored]);
    }
    assert.deepEqual(snapshot.charges.map(c => [c.id, c.status, c.amount_micros, c.actual_micros]), [
      [held.id, live ? 'reserved' : 'uncertain', 79000, null], [paid.id, 'settled', 50000, 32000],
    ]);
    assert.equal(snapshot.agents.find(a => a.id === reviewer.id).revoked, restored);
    assert.equal(snapshot.agents.find(a => a.id === retired.id).revoked, true);
    reject({ AGORA_TOKEN: retired.token }, /401 Unauthorized/, 'snapshot');
    const replies = page => page.messages.map(m => [m.id, m.reply_to, m.kind, m.body]);
    assert.deepEqual(replies(cli('inbox')), [pending]);
    assert.deepEqual(replies(cli('history', '--archived')), [archived]);
    assert.deepEqual(cli('revisions', 'build.status').facts, [correction, initial]);
    assert.deepEqual(cli('rules'), rules);
    const worker = cli('worker', 'status');
    assert.equal(worker.enabled, !restored);
    assert.deepEqual(worker.recent.map(r => [r.id, r.status]), [[local.id, restored ? 'released' : 'queued']]);
    assert.deepEqual(cli('queue').requests.map(q => [q.id, q.state, q.attempt, q.claimed_by]), [
      [queued.id, 'ready', 0, null], [job.id, live ? 'claimed' : 'uncertain', 1, reviewer.id],
      [local.id, restored ? 'unmatched' : 'local', 0, null],
    ]);
    assert.equal(readFileSync(effects, 'utf8'), `${job.id}\n`);
  }

  function checkConsumer(actor) {
    connect(actor);
    publish(actor);
    assert.deepEqual(as(actor, 'inbox').messages.map(m => m.id), [queued.id]);
    reject(actor, /409 Conflict/, 'claim', job.id);
  }

  checkState('live');
  save('trusted');
  const prior = verify('trusted');
  assert.equal(prior.schema_version, 8);
  await stop();
  binary = current;
  await start(source);
  reject(reviewer.actor, /409 Conflict/, 'finish', job.id, 'Stale worker');
  checkConsumer(reviewer.actor);
  checkState('upgraded');
  cli('send', 'upgrade.marker', 'Not in the pre-upgrade generation');
  save('damaged');
  const upgraded = verify('damaged');
  assert(upgraded.schema_version > prior.schema_version);
  assert.equal(upgraded.messages, prior.messages + 1);
  interrupt(recipient);
  truncateSync(join(root, 'damaged', 'snapshot.age'), 16);
  reject({}, /Cannot verify snapshot/, 'archive', 'verify', 'damaged', ...identity);
  reject({}, /size or SHA-256/, 'archive', 'restore', 'damaged', 'rejected', ...identity);
  assert(!existsSync(join(root, 'rejected')));
  await stop();

  // Roll back only into a new home, never by opening the migrated DB with the older executable.
  async function recover(name) {
    const started = performance.now();
    const report = verify('trusted');
    assert.equal(report.schema_version, prior.schema_version);
    assert.equal(report.messages, prior.messages);
    const home = join(root, name);
    output(binary, ['archive', 'restore', 'trusted', home, ...identity]);
    await start(home);
    reject({ AGORA_HOME: source }, /401 Unauthorized/, 'snapshot');
    reject(reviewer.actor, /401 Unauthorized/, 'snapshot');
    assert.deepEqual(cli('history', '--topic', 'upgrade.marker').messages, []);
    const replacement = enroll();
    assert.notEqual(replacement.id, reviewer.id);
    checkConsumer(replacement.actor);
    assert.deepEqual(as(replacement.actor, 'history', '--kind', 'direct').messages, []);
    reject({}, /409 Conflict.*paused/i, 'reserve', '1', 'Must stay blocked');
    cli('send', 'build.ready', 'Do not route while paused');
    checkState('restored');
    const elapsed = Math.round(performance.now() - started);
    await stop();
    await start(home);
    checkConsumer(replacement.actor);
    checkState('restored');
    await stop();
    return elapsed;
  }

  const recoveryMs = await recover('recovered');
  binary = previous;
  const rollbackMs = await recover('rollback');
  console.log('passed', JSON.stringify({ versions, schemas: [prior.schema_version, upgraded.schema_version],
    recoveryMs, rollbackMs, messages: prior.messages, facts: prior.facts, replayedEffects: 0 }));
} finally {
  await stop();
  rmSync(root, { force: true, recursive: true });
}
