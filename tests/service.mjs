import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

export async function service(binary) {
  const home = await mkdtemp(join(tmpdir(), 'agora-test-'));
  let daemon, url, owner;
  async function stop() {
    if (!daemon?.pid || daemon.exitCode !== null || daemon.signalCode) return;
    const done = once(daemon, 'exit');
    daemon.kill('SIGKILL');
    await done;
  }
  async function close() {
    await stop();
    await rm(home, { recursive: true, force: true });
  }
  async function start() {
    daemon = spawn(resolve(binary), ['serve', '--port', '0', '--home', home], {
      cwd: home, env: { HOME: home, PATH: '' }, stdio: ['ignore', 'ignore', 'pipe'],
    });
    const lines = createInterface({ input: daemon.stderr });
    const [banner] = await Promise.race([
      once(lines, 'line', { signal: AbortSignal.timeout(10000) }),
      once(daemon, 'exit').then(() => { throw new Error('Agora exited before startup'); }),
    ]);
    const match = /^Agora listening on (http:\/\/127\.0\.0\.1:\d+)$/.exec(banner);
    assert(match, 'Expected a private loopback service');
    url = match[1];
    owner = { token: (await readFile(join(home, 'owner.token'), 'utf8')).trim() };
  }
  async function call(actor, op, args = {}, expected = 200) {
    const response = await fetch(`${url}/api/${op}`, {
      method: 'POST', signal: AbortSignal.timeout(10000),
      headers: { authorization: `Bearer ${actor.token}`, 'content-type': 'application/json' },
      body: JSON.stringify({ thread: actor.thread, nonce: crypto.randomUUID(), ...args }),
    });
    const result = await response.json();
    assert(Array.isArray(expected) ? expected.includes(response.status) : expected === response.status,
      `${op}: ${response.status} ${result.error ?? ''}`);
    return result;
  }
  try {
    await start();
    return {
      home,
      get url() { return url; },
      get owner() { return owner; },
      call, close,
      async restart() { await stop(); await start(); },
    };
  } catch (error) {
    await close();
    throw error;
  }
}
