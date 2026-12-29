import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { appendFile, copyFile, mkdir, mkdtemp, readFile, rm, stat } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { chromium } from 'playwright-core';

const [, , input, executablePath] = process.argv;
assert(input, 'Usage: node web/install.e2e.mjs PREVIEW_DIRECTORY CHROMIUM');
const archive = process.platform === 'darwin' ? 'agora-macos-arm64.tar.gz' : 'agora-linux-x86_64.tar.gz';
const root = await mkdtemp(join(tmpdir(), 'Agora trial '));
const home = join(root, 'First user');
const restored = join(root, 'Recovered user');
const install = join(root, 'Unpacked preview');
const snapshot = join(root, 'Offline backup');
const binary = join(install, 'agora');
const question = 'What does the client need to fetch the next page?';
const answer = 'Pass the next cursor from the previous response.';
const startTime = performance.now();
const elapsed = () => Math.round(performance.now() - startTime);
let daemon, browser, page, url;

function run(args, extra = {}, failure) {
  const result = spawnSync(binary, args, {
    cwd: install, env: { HOME: home, PATH: '', AGORA_URL: url, ...extra }, encoding: 'utf8', timeout: 8000,
  });
  if (result.error) throw result.error;
  if (failure) {
    assert.equal(result.status, 1, `${args[0]} should fail`);
    assert.match(result.stderr, failure);
    return;
  }
  assert.equal(result.status, 0, `${args[0]}: ${result.stderr}`);
  if (result.stdout.trim()) return JSON.parse(result.stdout);
}

async function unpack() {
  await mkdir(install);
  execFileSync('tar', ['-xzf', resolve(input, archive), '-C', install]);
  assert((await stat(binary)).mode & 0o100);
}

async function start(user) {
  daemon = spawn(binary, ['serve', '--port', '0'], {
    cwd: install, env: { HOME: user, PATH: '' }, stdio: ['ignore', 'ignore', 'pipe'],
  });
  const lines = createInterface({ input: daemon.stderr });
  const [banner] = await Promise.race([
    once(lines, 'line', { signal: AbortSignal.timeout(8000) }),
    once(daemon, 'exit').then(() => { throw new Error('Fresh service exited'); }),
  ]);
  url = /^Agora listening on (http:\/\/127\.0\.0\.1:\d+)$/.exec(banner)?.[1];
  assert(url, 'Expected a loopback service');
  const workspace = join(user, '.agora');
  assert.equal((await stat(workspace)).mode & 0o077, 0);
  const tokenPath = join(workspace, 'owner.token');
  assert.equal((await stat(tokenPath)).mode & 0o077, 0);
  const token = (await readFile(tokenPath, 'utf8')).trim();
  page = await browser.newPage();
  page.setDefaultTimeout(6000);
  await page.goto(`${url}/#token=${token}`);
  await page.waitForURL(current => current.href === `${url}/`);
  return token;
}

async function stop() {
  await page?.close();
  if (!daemon?.pid || daemon.signalCode || daemon.exitCode !== null) return;
  const finished = once(daemon, 'exit', { signal: AbortSignal.timeout(5000) });
  daemon.kill('SIGINT');
  await finished;
}

const button = (name, scope = page) => scope.getByRole('button', { name, exact: true });
const inbox = () => page.getByRole('navigation', { name: 'Thread sections' }).getByRole('button', { name: /^Inbox/ });
async function reopen() {
  await inbox().click();
  await button('Archived').click();
  await page.getByRole('searchbox', { name: 'Search archived messages' }).fill('cursor');
  await button('Search').click();
  await button('Conversation').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByText(question, { exact: true }).waitFor();
  await dialog.getByText(answer, { exact: true }).waitFor();
  await button('Close', dialog).click();
}

try {
  await mkdir(home);
  await mkdir(restored);
  await unpack();
  browser = await chromium.launch({ executablePath });
  const owner = await start(home);
  await page.getByLabel('Thread title').fill('Orders API');
  await button('Create thread').click();
  await button('Request').click();
  await page.getByLabel('Topic', { exact: true }).fill('review.orders');
  await page.getByLabel('Message', { exact: true }).fill(question);
  await button('Post request').click();
  await page.getByText(question, { exact: true }).waitFor();
  await button('Queue').click();
  await page.getByText('Nobody else subscribes to this topic.').waitFor();
  await button('Agents').click();
  await button('Enroll agent').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Agent name').fill('reviewer');
  await dialog.getByLabel('Topic subscriptions').fill('review.#');
  await button('Enroll agent', dialog).click();
  await dialog.getByRole('heading', { name: 'reviewer enrolled' }).waitFor();
  const credential = key => dialog.locator('label').filter({ hasText: key }).locator('input').inputValue();
  assert.equal(await credential('AGORA_URL'), url);
  const agent = { AGORA_THREAD: await credential('AGORA_THREAD'), AGORA_TOKEN: await credential('AGORA_TOKEN') };
  const [request] = run(['inbox'], agent).messages;
  assert.equal(request.body, question);
  agent.AGORA_CONNECTION = run(['register'], agent).connection;
  assert.equal(run(['claim', request.id], agent).status, 'claimed');
  run(['finish', request.id, answer], agent);
  run(['disconnect'], agent);
  await button('Done', dialog).click();
  await inbox().click();
  await page.getByText(answer, { exact: true }).waitFor();
  await button('Acknowledge').click();
  await page.getByText('Inbox clear').waitFor();
  const handoffMs = elapsed();
  run(['serve', '--port', '0'], {}, /Another Agora instance/);
  const conflict = join(root, 'Port conflict');
  await mkdir(conflict);
  run(['serve', '--port', new URL(url).port], { HOME: conflict }, /Cannot bind/);
  run(['archive', 'snapshot', snapshot]);
  assert.equal(run(['archive', 'verify', snapshot]).messages, 2);
  await stop();
  await rm(install, { recursive: true });
  await unpack();
  assert(await start(home) === owner, 'Reinstall lost the original workspace');
  await reopen();
  const reinstallMs = elapsed() - handoffMs;
  await button('Agents').click();
  await button('Revoke').click();
  await button('Revoke access', page.getByRole('dialog')).click();
  await page.getByText('Revoked', { exact: true }).waitFor();
  run(['inbox'], agent, /401 Unauthorized/);
  await stop();
  run(['archive', 'restore', snapshot, join(restored, '.agora')]);
  assert(await start(restored) !== owner, 'Restore reused the original credential');
  run(['snapshot'], { AGORA_TOKEN: owner }, /401 Unauthorized/);
  run(['inbox'], agent, /401 Unauthorized/);
  assert.equal(run(['workspace'], { HOME: restored }).paused, true);
  await reopen();
  const damaged = join(root, 'Damaged');
  await mkdir(damaged);
  for (const file of ['manifest.json', 'snapshot.sqlite']) await copyFile(join(snapshot, file), join(damaged, file));
  await appendFile(join(damaged, 'snapshot.sqlite'), 'corrupt');
  run(['archive', 'restore', damaged, join(root, 'Rejected')], {}, /size or SHA-256/);
  await assert.rejects(stat(join(root, 'Rejected')), { code: 'ENOENT' });
  console.log('passed: fresh dashboard to CLI handoff, port and lock conflicts, reinstall, revocation, offline restore and corruption',
    { platform: process.platform, handoffMs, reinstallMs, totalMs: elapsed() });
} finally {
  try { await stop(); } finally {
    await browser?.close();
    await rm(root, { recursive: true, force: true });
  }
}
