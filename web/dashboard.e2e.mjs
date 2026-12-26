import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { service } from '../tests/service.mjs';

const [, , binary, executablePath] = process.argv;
assert(binary, 'Usage: node web/dashboard.e2e.mjs PATH_TO_AGORA [PATH_TO_CHROMIUM]');
const server = await service(binary);
const { call, owner } = server;
let browser;
try {
  const { id: thread } = await call(owner, 'create_thread', { title: 'Release' });
  const scoped = (op, data) => call(owner, op, { ...data, thread });
  const policy = { limit_micros: 0, max_actions: 7, max_parallel: 1, expires_at: Date.now() + 3600000 };
  await scoped('budget', policy);
  await call(owner, 'workspace_budget', policy);
  const announcement = await scoped('send', { kind: 'event', topic: 'review.done', body: 'Release approved' });
  const peer = await scoped('enroll', { name: 'Reviewer', topics: [] });
  const dm = await call(peer, 'send', { kind: 'direct', topic: 'private.review', to: 'owner', body: 'Confidential findings' });

  browser = await chromium.launch({ executablePath });
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  const button = (name, root = page) => root.getByRole('button', { name, exact: true });
  const dialog = page.getByRole('dialog');
  const field = name => dialog.getByRole('textbox', { name, exact: true });
  const save = async name => {
    await button(name, dialog).click();
    await dialog.waitFor({ state: 'hidden' });
  };
  await page.goto(server.url);
  await page.getByText(`agora --url ${server.url} open`).waitFor();
  await page.getByLabel('Owner token').fill(owner.token);
  await button('Connect').click();
  await page.getByRole('article').filter({ hasText: announcement.body }).getByText('Save to Knowledge').click();
  await field('Key').fill('decision');
  await save('Save fact');
  await button('Knowledge').click();
  await button('Open conversation').click();
  await dialog.getByText(announcement.body, { exact: true }).waitFor();
  const child = await scoped('send', { kind: 'request', topic: 'review.cost', body: 'Check the limit', reply_to: announcement.id });
  await call(peer, 'send', { kind: 'event', topic: 'review.result', body: 'Limit checked', reply_to: child.id });
  await button('Work trail', dialog).click();
  const leaf = dialog.getByRole('article').filter({ hasText: 'Limit checked' });
  await button('Open message', leaf).click();
  await dialog.getByText('Limit checked', { exact: true }).waitFor();
  await button('Work trail', dialog).click();
  await dialog.getByText(announcement.body, { exact: true }).waitFor();
  await button('Close', dialog).click();

  await page.setViewportSize({ width: 375, height: 812 });
  await page.getByRole('button', { name: /^Inbox/ }).click();
  await button('Save to Knowledge').click();
  assert.equal(await field('Public summary').inputValue(), '');
  assert(!(await dialog.innerText()).includes(dm.body));
  await field('Key').fill('assessment');
  await field('Public summary').fill('Ready');
  const confirm = dialog.getByRole('checkbox');
  await confirm.check();
  await field('Public summary').fill('Owner approved');
  assert(await button('Share summary').isDisabled());
  await confirm.check();
  await save('Share summary');
  assert.deepEqual((await scoped('inbox')).messages.map(m => m.id), [dm.id]);
  const { facts } = await call(peer, 'context');
  assert.deepEqual(facts.map(f => [f.key, f.value, f.source]), [
    ['assessment', 'Owner approved', null],
    ['decision', announcement.body, `agora:message:${announcement.id}`],
  ]);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);

  await button('Archived').click();
  await page.getByText('No archived messages yet').waitFor();
  await button('Pending').click();
  await button('Acknowledge').click();
  await page.getByText('Inbox clear').waitFor();
  await button('Archived').click();
  await page.getByText(dm.body, { exact: true }).waitFor();
  assert.equal(await button('Acknowledge').count(), 0);
  const search = page.getByRole('searchbox', { name: 'Search archived messages' });
  await search.fill('not present');
  await button('Search').click();
  await page.getByText('No matching messages').waitFor();
  await search.fill('findings');
  await button('Search').click();
  await button('Conversation').click();
  await dialog.getByText(dm.body, { exact: true }).waitFor();
  await call(owner, 'create_thread', { title: 'Newer thread' });
  await page.reload();
  await dialog.getByText(dm.body, { exact: true }).waitFor();
  assert.equal(await page.getByLabel('Thread', { exact: true }).inputValue(), thread);
  assert.equal(page.url(), `${server.url}/`);
  await button('Close', dialog).click();
  assert.equal(await button('Archived').getAttribute('aria-pressed'), 'true');
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await button('Pending').click();
  await page.getByText('Inbox clear').waitFor();
  assert.deepEqual((await scoped('inbox')).messages, []);

  await page.setViewportSize({ width: 1200, height: 900 });
  await button('Agents').click();
  await button('Connect omp').click();
  assert((await dialog.locator('pre').innerText()).startsWith(`agora --url ${server.url} --thread ${thread} omp `));
  assert(!(await dialog.locator('pre').innerText()).includes('--assist'));
  await dialog.getByRole('checkbox', { name: /Assist with requests/ }).check();
  assert((await dialog.locator('pre').innerText()).endsWith(' --assist'));
  await button('Close', dialog).click();
  await button('Enroll agent').click();
  await field('Agent name').fill('Reader');
  await button('Enroll agent', dialog).click();
  assert.equal(await dialog.getByRole('textbox', { name: /AGORA_URL/ }).inputValue(), server.url);
  await save('Done');
  await button('Budget').click();
  for (const workspace of [false, true]) {
    const edit = workspace ? 'Edit workspace limits' : 'Edit limits';
    const resume = workspace ? 'Resume workspace' : 'Resume';
    const pause = workspace ? 'Pause all budgets' : 'Pause';
    const pauseAgain = () => workspace ? call(owner, 'pause_all') : scoped('pause');
    const read = async () => workspace ? (await call(owner, 'workspace')).budget : (await scoped('snapshot')).budget;
    await button(edit).click();
    await dialog.getByRole('spinbutton', { name: 'Maximum actions' }).fill('100');
    await pauseAgain();
    await button('Save limits', dialog).click();
    await dialog.getByText(/Budget changed/).waitFor();
    assert.equal((await read()).max_actions, 7);
    await button('Cancel', dialog).click();
    await button(resume).click();
    await pauseAgain();
    await button(resume, dialog).click();
    await dialog.getByText(/Budget changed/).waitFor();
    assert.equal((await read()).paused, true);
    await button('Cancel', dialog).click();
    await button(resume).click();
    assert(!(await dialog.innerText()).includes('Budget changed'));
    await save(resume);
    await button(pause).waitFor();
    assert.equal((await read()).paused, false);
  }
  await button('Disconnect').click();
  await page.getByLabel('Owner token').waitFor();
  assert.equal(await page.evaluate(() => history.state), null);
  console.log('passed: source conversation, private consent, archived reload, custom port enrollment, mobile layout and stale owner approvals');
} finally {
  await Promise.all([browser?.close(), server.close()]);
}
