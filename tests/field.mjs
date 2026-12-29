import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { service } from './service.mjs';

const binary = resolve(process.argv[2]);
const workspace = await service(binary);
const { home } = workspace;
const repos = [join(home, 'sentinel-one'), join(home, 'sentinel-two')];
const env = { HOME: home, AGORA_HOME: home, PATH: process.env.PATH, AGORA_URL: 'http://127.0.0.1:0' };
const cli = (args, { cwd = repos[0], input, ...vars } = {}) => execFileSync(binary, args, {
  env: { ...env, ...vars }, cwd, timeout: 5000, input: JSON.stringify(input), encoding: 'utf8', stdio: 'pipe',
});
const field = (args, opts) => JSON.parse(cli(['memory', 'field', ...args], opts));
const report = () => field(['report', '--details']);
const root = join(home, 'absent-vault');
async function session(id, cwd, usd, { timestamp = new Date().toISOString(), task = 'sentinel', tools = [], stop = 'stop' } = {}) {
  const file = join(home, `sentinel-${id}.jsonl`);
  const rows = [{ type: 'session', id: `sentinel-${id}`, version: 3, cwd, timestamp }];
  if (['b', 'd', 'f', 'h', 'j', 'l'].includes(id)) {
    rows.push({ type: 'custom', customType: 'agora.brief', data: { customType: 'agora.personal', chars: 100, bytes: 120 } });
  } else {
    rows.push({ type: 'custom', customType: 'committed-head', data: { systemPrompt: ['<kb-context mode="lean">sentinel</kb-context>'] } });
  }
  const message = (role, data) => rows.push({ type: 'message', message: { role, ...data } });
  message('user', { content: task });
  const answer = (stopReason, content) => message('assistant', {
    stopReason, content, provider: 'sentinel', model: 'sentinel',
    usage: { input: 10, output: 5, cacheRead: 3, cacheWrite: 2, totalTokens: 20, cost: { total: usd } },
  });
  for (const [i, name] of tools.entries()) {
    answer('toolUse', [{ type: 'toolCall', id: String(i), name, arguments: { path: join(root, 'sentinel') } }]);
    message('toolResult', { toolCallId: String(i), toolName: name, isError: false, content: [{ type: 'text', text: 'sentinel' }] });
  }
  answer(stop, [{ type: 'text', text: 'sentinel' }]);
  await writeFile(file, rows.map(row => JSON.stringify(row)).join('\n'));
  return file;
}
const finish = (id, input, a, b) => field(['finish', id, '--kb-root', root,
  ...(a ? ['--baseline', a] : []), ...(b ? ['--trial', b] : [])], { input });
try {
  for (const cwd of repos) execFileSync('git', ['init', '-q', cwd], { env });
  const nested = join(repos[0], 'sub');
  await mkdir(nested);
  assert.throws(() => field(['start'], { cwd: home }), /Git checkout/);
  for (const vars of [{ AGORA_THREAD: 't' }, { AGORA_TOKEN: 'agent' }, { AGORA_LAUNCHED: '1' }]) {
    assert.throws(() => field(['report'], vars), /owner/);
    assert.throws(() => field(['start'], vars), /owner/);
  }
  assert.throws(() => field(['start', '--day', '2020-01-01']), /unexpected/);
  assert.equal(report().gates.lower_estimated_usd, null);
  const start = ['start', '--nonce', 'sentinel-nonce'];
  const first = field(start);
  assert.deepEqual(field(start, { cwd: nested }), first);
  assert.throws(() => field(start, { cwd: repos[1] }), /Nonce/);
  assert.deepEqual(report().pending.map(row => row.id), [first.id]);
  const form = field(['form']);
  assert.equal(form.trial.evidence, null);
  const outcome = { decision: true, evidence: true, owner: true, next: true, relays: 0, catchup_ms: 10000,
    journal_complete: true, mandatory_rules: true, human_lookup_ms: 150, initial_memory_tokens: 1200 };
  const review = { baseline: { ...outcome, relays: 1 }, trial: outcome, independent: true, equivalent_conditions: true,
    no_vault: true, blocked_task: true, fresh_agent: true, offline: true, incidents: [] };
  const a = await session('a', repos[0], 1, { tools: ['read'] });
  const b = await session('b', nested, 0.125, { tools: ['agora_journal_read', 'agora_journal_append', 'agora_note_amend'] });
  assert.throws(() => finish(first.id, { ...review, body: 'sentinel' }, a, b), e => !e.stderr.includes('sentinel') && e.stderr.includes('Invalid review'));
  assert.throws(() => finish(first.id, review, a, a), /Duplicate session/);
  assert.throws(() => finish(first.id, review, a), /missing session/);
  const stale = await session('stale', repos[0], 1, { timestamp: 1 });
  assert.throws(() => finish(first.id, review, stale, b), /fresh sessions/);
  const foreign = await session('foreign', repos[1], 1);
  assert.throws(() => finish(first.id, review, foreign, b), /repository/);
  const receipt = finish(first.id, review, a, b);
  assert.deepEqual(finish(first.id, review, a, b), receipt);
  assert.throws(() => finish(first.id, { ...review, correction: true }, a, b), /already closed/);
  await workspace.restart();
  const single = report();
  assert.equal(single.attempts, 1);
  assert.equal(single.comparable_pairs, 1);
  assert.equal(single.trial.total.tokens.cache_read, 12);
  assert.equal(single.trial_minus_baseline.estimated_usd, -1.5);
  assert.equal(single.gates.blocked_task, true);
  assert.equal(single.gates.ten_pairs, false);
  assert.equal(single.gates.fewer_relays, true);
  const context = single.details[0].result.trial.context;
  assert.deepEqual([context.memory_reads, context.memory_writes, context.retrieval_results], [1, 2, 1]);
  assert.equal(single.details[0].result.baseline.context.kb_reads, 1);
  const second = field(['start'], { cwd: nested });
  const c = await session('c', repos[0], 1);
  assert.throws(() => finish(second.id, review, c, a), /fresh sessions|already counted/);
  const d = await session('d', repos[0], 0);
  finish(second.id, { ...review, trial: { ...outcome, evidence: false, miss: 'evidence' } }, c, d);
  const unpriced = report();
  assert.equal(unpriced.trial_minus_baseline.estimated_usd, null);
  assert.equal(unpriced.trial.without_relay, 1);
  assert.equal(unpriced.gates.independent_recovery_80pct, false);
  assert.equal(unpriced.gates.evidence_at_least_baseline, false);
  assert.equal(unpriced.trial.misses.evidence, 1);
  assert.equal(unpriced.gates.two_repositories, false);
  const third = field(['start'], { cwd: repos[1] });
  const reserved = field(['start'], { cwd: repos[1] });
  const partial = { ...review, trial: { miss: 'interrupted' }, incidents: ['loss'] };
  const e = await session('e', repos[1], 1);
  const f = await session('f', repos[1], 1, { stop: 'aborted' });
  finish(third.id, partial, e, f);
  assert.throws(() => finish(reserved.id, review, f, e), /already counted/);
  finish(reserved.id, { baseline: { miss: 'unavailable' }, trial: { miss: 'delivery' } });
  const other = field(['start'], { cwd: repos[1] });
  finish(other.id, review, await session('g', repos[1], 1), await session('h', repos[1], 1));
  const contaminated = field(['start']);
  const observed = finish(contaminated.id, review, await session('i', repos[0], 1), await session('j', repos[0], 1, { tools: ['read'] }));
  assert.equal(observed.vault_observed, true);
  const mismatch = field(['start']);
  finish(mismatch.id, review, await session('k', repos[0], 1), await session('l', repos[0], 1, { task: 'different' }));
  field(['start']);
  const all = report();
  assert.equal(all.attempts, 8);
  assert.equal(all.comparable_pairs, 3);
  assert.equal(all.pending.length, 1);
  assert.equal(all.trial_minus_baseline, null);
  assert.equal(all.gates.no_incidents, false);
  assert.equal(all.gates.two_repositories, true);
  assert.equal(all.gates.five_working_days, false);
  assert.equal(all.gates.lower_estimated_usd, null);
  assert.equal(all.trial.sessions, 6);
  assert.equal(JSON.stringify(all).includes('sentinel'), false);
  const backup = join(home, 'backup');
  const restored = join(home, 'restored');
  cli(['archive', 'snapshot', backup]);
  const bytes = await readFile(join(backup, 'snapshot.sqlite'));
  assert(!bytes.includes('sentinel'));
  assert(!bytes.includes(home));
  await rm(a);
  await rm(b);
  cli(['archive', 'restore', backup, restored]);
  assert.deepEqual(field(['report', '--details'], { AGORA_HOME: restored }), all);
  console.log('passed: isolated field intake, incomplete attempts, private usage, two roots, recovery');
} finally {
  await workspace.close();
}
