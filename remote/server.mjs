import { randomUUID } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { pathToFileURL } from 'node:url';

const files = new Map([
  ['/', 'text/html; charset=utf-8'], ['/app.js', 'text/javascript'], ['/style.css', 'text/css'],
  ['/agora.svg', 'image/svg+xml'], ['/departure-mono.woff2', 'font/woff2'], ['/DepartureMono-LICENSE.txt', 'text/plain'],
]);

function sealed(value) {
  return typeof value?.iv === 'string' && /^[\w-]{16}$/.test(value.iv) &&
    typeof value.data === 'string' && /^[\w-]{22,}$/.test(value.data);
}

export function relay(directory = new URL('./', import.meta.url)) {
  const pending = new Map();
  let listener;
  function deliver() {
    if (!listener) return;
    for (const [ticket, item] of pending) {
      if (item.delivered) continue;
      item.delivered = true;
      listener(200, {ticket, ...item.frame});
      listener = undefined;
      break;
    }
  }
  const server = createServer({ headersTimeout: 5000, requestTimeout: 10000 }, async (req, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('Referrer-Policy', 'no-referrer');
    res.setHeader('Content-Security-Policy', "default-src 'self'; base-uri 'none'; form-action 'none'; object-src 'none'; frame-ancestors https://huggingface.co");
    const finish = (status, value) => {
      res.writeHead(status, {'Content-Type':'application/json'});
      res.end(JSON.stringify(value));
    };
    const path = req.url.split('?')[0];
    if (req.method === 'GET' && files.has(path)) {
      try {
        const data = await readFile(new URL(path === '/' ? 'index.html' : path.slice(1), directory));
        res.writeHead(200, {'Content-Type':files.get(path)});
        res.end(data);
      } catch { finish(404); }
      return;
    }
    if (req.method === 'GET' && path === '/health') return finish(200, {version:1});
    if (req.method !== 'POST' || !['/v1/exchange','/v1/next','/v1/return'].includes(path)) return finish(404);
    if (req.headers['content-type'] !== 'application/json') return finish(415);
    const limit = path === '/v1/return' ? 2097152 : 32768;
    if (Number(req.headers['content-length']) > limit) return finish(413);
    let body = '', frame;
    try {
      req.setEncoding('utf8');
      for await (const chunk of req) {
        if (body.length + chunk.length > limit) return finish(413);
        body += chunk;
      }
      frame = JSON.parse(body);
    } catch { return finish(400); }
    if (path === '/v1/next') {
      if (listener) return finish(409);
      listener = finish;
      const timer = setTimeout(() => { if (listener === finish) { listener = undefined; finish(204); } }, 15000);
      res.once('close', () => { clearTimeout(timer); if (listener === finish) listener = undefined; });
      deliver();
    } else if (path === '/v1/exchange') {
      if (!sealed(frame) || typeof frame.id !== 'string' || !/^[a-f0-9]{32}$/.test(frame.id)) return finish(400);
      if (pending.size >= 16) return finish(503);
      const ticket = randomUUID();
      const timer = setTimeout(() => { pending.delete(ticket); finish(503); }, 12000);
      pending.set(ticket, {frame:{id:frame.id, iv:frame.iv, data:frame.data}, finish});
      res.once('close', () => { clearTimeout(timer); pending.delete(ticket); });
      deliver();
    } else {
      const item = pending.get(frame?.ticket);
      if (!item?.delivered) return finish(404);
      if (frame.denied !== true && !sealed(frame)) return finish(400);
      pending.delete(frame.ticket);
      if (frame.denied === true) item.finish(403);
      else item.finish(200, {iv:frame.iv, data:frame.data});
      finish(204);
    }
  });
  server.maxConnections = 80;
  return server;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) relay().listen(7860, '0.0.0.0');
