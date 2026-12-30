import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname } from 'node:path';
import { chromium, devices } from 'playwright-core';

const [, , executablePath] = process.argv;
assert(executablePath, 'Usage: node web/alerts.e2e.mjs CHROME_PATH');
const types = {
  '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.webmanifest': 'application/manifest+json', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.woff2': 'font/woff2',
};
const server = createServer(async (req, res) => {
  const path = req.url === '/' ? '/index.html' : req.url;
  const type = types[extname(path)];
  if (!type || !/^\/[\w.-]+$/.test(path)) return res.writeHead(404).end();
  try {
    const content = await readFile(new URL(`../alerts${path}`, import.meta.url));
    res.writeHead(200, { 'Content-Type': type }).end(content);
  } catch (error) {
    res.writeHead(error.code === 'ENOENT' ? 404 : 500).end();
  }
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const origin = `http://127.0.0.1:${server.address().port}`;
let browser;

async function checkPhone() {
  const phone = await browser.newPage(devices['iPhone 13']);
  phone.setDefaultTimeout(5000);
  await phone.goto(origin);
  const guidance = phone.locator('#install');
  await guidance.waitFor();
  assert.match(await guidance.innerText(), /Add to Home Screen/i);
  assert(await phone.locator('#setup').isHidden());
  assert.equal(await phone.evaluate(async () => !!await navigator.serviceWorker.getRegistration()), false);
  await phone.close();
}

async function checkManifest(cdp, page) {
  const { url, data, errors } = await cdp.send('Page.getAppManifest');
  assert.deepEqual(errors, []);
  const manifest = JSON.parse(data);
  assert.equal(manifest.name, 'Agora Alerts');
  assert.equal(manifest.display, 'standalone');
  for (const path of [manifest.start_url, manifest.scope]) assert.equal(new URL(path, url).href, `${origin}/`);
  const icons = await page.evaluate(async ({ icons, url }) => {
    const sources = [document.querySelector('link[rel="apple-touch-icon"]').href,
      ...icons.map(icon => new URL(icon.src, url).href)];
    return Promise.all(sources.map(async src => {
      const image = new Image();
      image.src = src;
      await image.decode();
      return `${image.naturalWidth}x${image.naturalHeight}`;
    }));
  }, { icons: manifest.icons, url });
  assert.equal(icons.shift(), '180x180');
  assert.deepEqual(icons, manifest.icons.map(icon => icon.sizes));
  for (const size of ['192x192', '512x512']) assert(icons.includes(size));
}

async function checkPush() {
  const page = await browser.newPage({ permissions: ['notifications'] });
  page.setDefaultTimeout(5000);
  const cdp = await page.context().newCDPSession(page);
  const registered = new Promise(resolve => {
    cdp.on('ServiceWorker.workerRegistrationUpdated', ({ registrations }) => {
      for (const registration of registrations) {
        if (registration.scopeURL === `${origin}/` && !registration.isDeleted) resolve(registration.registrationId);
      }
    });
  });
  await cdp.send('ServiceWorker.enable');
  await page.goto(origin);
  await page.getByLabel('Setup code').waitFor();
  await checkManifest(cdp, page);
  const registrationId = await Promise.race([
    registered,
    once(AbortSignal.timeout(5000), 'abort').then(() => { throw new Error('Missing Alerts worker registration'); }),
  ]);
  const worker = page.context().serviceWorkers().find(worker => worker.url() === `${origin}/sw.js`);
  assert(worker, 'Missing Alerts worker');
  // CDP queues a push; observe dispatch even for messages which must be ignored.
  async function push(payload) {
    const data = typeof payload === 'string' ? payload : JSON.stringify(payload);
    const delivery = await worker.evaluateHandle(() => ({
      dispatched: new Promise(resolve => {
        const timer = setTimeout(() => resolve(false), 5000);
        self.addEventListener('push', () => { clearTimeout(timer); resolve(true); }, { once: true });
      }),
    }));
    await cdp.send('ServiceWorker.deliverPushMessage', { origin, registrationId, data });
    assert(await delivery.evaluate(({ dispatched }) => dispatched), `Missing push: ${data}`);
    await delivery.dispose();
  }

  const space = 'https://huggingface.co/spaces/example-org/Agora_Remote';
  const session = `${space}#session=0123456789abcdef0123456789abcdef`;
  for (const payload of [
    '{invalid', null, { event: 'unknown', url: session }, { event: 'finished' },
    { event: 'test', url: session }, { event: 'input', url: space },
    { event: 'finished', url: `${session}0` },
    { event: 'input', url: session.replace('https:', 'http:') },
    { event: 'input', url: session.replace('huggingface.co', 'huggingface.co.example.org') },
    { event: 'finished', url: session.replace('example-org', 'other/../example-org') },
    { event: 'test', url: `${space}.git` }, { event: 'test', url: `${space}?redirect=elsewhere` },
  ]) await push(payload);

  const service = 'notifications';
  await cdp.send('BackgroundService.startObserving', { service });
  await cdp.send('BackgroundService.setRecording', { service, shouldRecord: true });
  const expected = [];
  for (const [event, body, url] of [
    ['finished', 'Turn finished', session], ['input', 'Input needed', session], ['test', 'Notifications enabled', space],
  ]) {
    const [[{ backgroundServiceEvent }]] = await Promise.all([
      once(cdp, 'BackgroundService.backgroundServiceEventReceived', { signal: AbortSignal.timeout(5000) }),
      push({ event, url, text: 'Private conversation' }),
    ]);
    assert.equal(backgroundServiceEvent.eventName, 'Notification displayed');
    expected.push({ title: 'Agora', body, data: { event, url } });
    const notifications = await page.evaluate(async () => {
      const registration = await navigator.serviceWorker.ready;
      const visible = await registration.getNotifications();
      return visible.map(({ title, body, data }) => ({ title, body, data }));
    });
    assert.equal(notifications.length, expected.length);
    assert.deepEqual(new Set(notifications), new Set(expected));
  }
}

try {
  // Chromium bypasses proxies for loopback. Nothing else should reach the network.
  browser = await chromium.launch({
    executablePath, args: ['--proxy-server=127.0.0.1:1', '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1'],
  });
  await checkPhone();
  await checkPush();
  console.log('passed: Alerts iPhone guidance, app manifest, push notifications and target validation');
} finally {
  server.close();
  await browser?.close();
}
