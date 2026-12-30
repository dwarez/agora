import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { installReport } from '../scripts/install.mjs';

const report = installReport('1.2.3', { USER: 'private', HF_TOKEN: 'not-a-credential', AGORA_HOME: 'workspace' });
assert.equal(report.url, 'https://huggingface.co/api/telemetry/agora/install');
assert.equal(report.method, 'HEAD');
assert.equal(report.body, null);
assert.equal(report.credentials, 'omit');
assert.equal(report.redirect, 'error');
assert.deepEqual([...report.headers], [['user-agent', `agora/1.2.3; os/${process.platform}; arch/${process.arch}`]]);
for (const name of ['DO_NOT_TRACK', 'HF_HUB_DISABLE_TELEMETRY', 'HF_HUB_OFFLINE']) {
  assert.equal(installReport('1.2.3', { [name]: '1' }), undefined);
}

const home = mkdtempSync(join(tmpdir(), 'agora installer '));
try {
  const env = {
    ...process.env, HOME: home, XDG_CONFIG_HOME: join(home, 'config'), DO_NOT_TRACK: '1',
    CARGO_HOME: process.env.CARGO_HOME || join(homedir(), '.cargo'),
    RUSTUP_HOME: process.env.RUSTUP_HOME || join(homedir(), '.rustup'),
    npm_config_cache: process.env.npm_config_cache || join(homedir(), '.npm'),
  };
  const install = ['scripts/install.mjs', '--non-interactive'];
  execFileSync(process.execPath, install, { env, stdio: 'inherit' });
  const binary = join(home, '.local/bin/agora');
  const opts = { env: { HOME: home, XDG_CONFIG_HOME: env.XDG_CONFIG_HOME, PATH: '' }, encoding: 'utf8' };
  const access = action => JSON.parse(execFileSync(binary, ['hf', action], opts)).enabled;
  const trace = join(home, 'review.jsonl');
  const content = '{"type":"session","id":"demo","harness":"agora"}\n{"type":"message","message":{"role":"user","content":"test"}}\n';
  writeFileSync(trace, content);
  const digest = createHash('sha256').update(content).digest('hex');
  const commands = [
    ['backup', 'user/backups', '--recipient', 'age1test'],
    ['recover', 'user/backups', digest, join(home, 'restore'), '--identity', join(home, 'key')],
    ['upload-trace', trace, 'user/dataset', '--reviewed-sha256', digest],
  ];
  function checkGate(allowed) {
    assert.equal(access('status'), allowed);
    for (const command of commands) {
      const result = spawnSync(binary, ['archive', ...command], opts);
      assert.equal(result.status, 1);
      assert.match(result.stderr, allowed ? /Cannot run hf/ : /Hub access is off/);
    }
  }
  checkGate(false);
  const scoped = spawnSync(binary, ['hf', 'enable'], { ...opts, env: { ...opts.env, AGORA_TOKEN: 'scoped' } });
  assert.notEqual(scoped.status, 0);
  assert.equal(access('status'), false);
  assert.equal(access('enable'), true);
  checkGate(true);
  const existing = spawnSync(process.execPath, install, { env, encoding: 'utf8' });
  assert.notEqual(existing.status, 0);
  assert.match(existing.stderr, /--replace/);
  assert.equal(access('disable'), false);
  checkGate(false);
  console.log('passed: source install, overwrite protection, opt-in and revocation, telemetry payload and opt-outs');
} finally {
  rmSync(home, { recursive: true, force: true });
}
