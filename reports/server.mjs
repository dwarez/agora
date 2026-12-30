import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const codes = JSON.parse(readFileSync(new URL('./codes.json', import.meta.url)));
const allowed = new Set(codes.categories);
for (const operation of codes.operations) {
  for (const failure of codes.failures) allowed.add(`dashboard.${operation}.${failure}`);
}

function parse(body) {
  let value;
  try { value = JSON.parse(body); } catch { return; }
  if (!value || Object.keys(value).some(k => !['code','version','arch','os','error','user_description'].includes(k))) return;
  const { code, version, os, arch } = value;
  if (!allowed.has(code) || typeof version !== 'string' || !/^\d{1,3}\.\d{1,3}\.\d{1,3}(-dev|-rc\.[1-9]\d{0,2})?$/.test(version)) return;
  if (!['macos', 'linux', 'windows', 'other'].includes(os) || !['aarch64', 'x86_64', 'other'].includes(arch)) return;
  const { error, user_description } = value;
  if (error !== undefined) {
    if (!error || typeof error.code !== 'string' || !Object.hasOwn(codes.messages, error.code) ||
        error.message !== codes.messages[error.code] ||
        Object.keys(error).some(k => !['code','message','source','line','stack'].includes(k))) return;
    if ('source' in error || 'line' in error) {
      if (!codes.sources.some(s => error.source === `src/${s}.rs`) ||
          !Number.isInteger(error.line) || error.line < 1 || error.line > 99999) return;
    }
    if ('stack' in error && (!Array.isArray(error.stack) || error.stack.length > 10 ||
        !error.stack.every(frame => codes.frames.includes(frame)))) return;
  }
  if (user_description !== undefined && (typeof user_description !== 'string' ||
      !user_description.trim() || [...user_description].length > 500 ||
      /[\x00-\x09\x0b-\x1f\x7f-\x9f]/.test(user_description))) return;
  return JSON.stringify({ code, version, os, arch, error, user_description });
}

export function receiver(directory) {
  let credits = 10;
  let last = performance.now();
  const server = createServer({ headersTimeout: 5000, requestTimeout: 10000, maxHeaderSize: 16384 }, (req, res) => {
    const finish = status => { res.writeHead(status, { 'Cache-Control': 'no-store' }); res.end(); };
    if (req.method === 'GET' && req.url === '/') return finish(200);
    if (req.method !== 'POST' || req.url !== '/v1/reports') return finish(404);
    if (req.headers['content-type'] !== 'application/json') return finish(415);
    const length = Number(req.headers['content-length']);
    if (!length || length > 4096) return finish(413);
    let body = '';
    req.setEncoding('utf8');
    req.on('data', chunk => { body += chunk; });
    req.on('end', async () => {
      const report = parse(body);
      if (!report) return finish(400);
      const now = performance.now();
      credits = Math.min(10, credits + (now - last) / 30000);
      last = now;
      if (credits < 1) return finish(429);
      credits--;
      try {
        await writeFile(join(directory, `${randomUUID()}.json`), report, { flag: 'wx', mode: 0o600 });
      } catch {
        return finish(503);
      }
      finish(204);
    });
  });
  server.maxConnections = 64;
  return server;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) receiver('/reports').listen(7860, '0.0.0.0');
