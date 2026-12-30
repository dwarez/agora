import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, readdir, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { receiver } from '../reports/server.mjs';
import { service } from './service.mjs';

const binary = resolve(process.argv[2]);
const workspace = await service(binary);
const dir = await mkdtemp(join(tmpdir(), 'reports-'));
const server = receiver(dir);
try {
  const { call, owner } = workspace;
  const { id: thread } = await call(owner, 'create_thread', { title: 'Private project' });
  const agent = await call(owner, 'enroll', { thread, name: 'Private agent', topics: [] });
  const local = (actor, action, body) => fetch(`${workspace.url}/report/${action}`, {
    method: 'POST', headers: { authorization: `Bearer ${actor.token}`, 'content-type': 'application/json' },
    body: JSON.stringify(body),
  });
  const code = 'dashboard.memory_save.409';
  const response = await local(owner, 'preview', { code });
  assert.equal(response.status, 200);
  const preview = await response.json();
  const { report } = preview;
  assert.equal(report.code, code);
  assert.deepEqual(Object.keys(report).sort(), ['arch', 'code', 'os', 'version']);
  assert.equal((await local(agent, 'preview', { code })).status, 403);
  assert.equal((await local(agent, 'send', preview)).status, 403);
  assert.equal((await local(owner, 'preview', { code: 'dashboard.private_note.409' })).status, 400);
  assert.equal((await local(owner, 'send', { ...preview, report: { ...report, path: 'private' } })).status, 400);
  assert.equal((await local(owner, 'send', { ...preview, destination: workspace.url })).status, 400);
  const run = (category, env) => spawnSync(binary, ['report', category], { encoding: 'utf8', env, input: 'yes\n' });
  const cli = run('connection', { HF_HUB_OFFLINE: '1' });
  assert.equal(cli.status, 0);
  assert.match(cli.stdout, /Preview only/);
  assert.match(cli.stdout, /"code": "connection"/);
  assert.notEqual(run('connection', { AGORA_TOKEN: 'scoped' }).status, 0);
  assert.notEqual(run('unreviewed data', {}).status, 0);

  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const url = `http://127.0.0.1:${server.address().port}/v1/reports`;
  const send = async payload => (await fetch(url, {
    method: 'POST', headers: { 'content-type': 'application/json', 'user-agent': 'private-agent', 'x-forwarded-for': '192.0.2.1' },
    body: JSON.stringify(payload),
  })).status;
  for (const extra of [{ logs: 'private' }, { code: 'dashboard.private.500' }, { version: 'user-name' }, { os: 'hostname' }, { arch: ['x86_64'] }]) {
    assert.equal(await send({ ...report, ...extra }), 400);
  }
  for (const version of ['0.1.0-rc', '0.1.0-rc.0', '0.1.0-rc.1234', '0.1.0-rc.1+private', '0.1.0-rc.name']) {
    assert.equal(await send({ ...report, version }), 400);
  }
  assert.equal(await send({ message: 'x'.repeat(4097) }), 413);
  const diagnostic = { code: 'EMPTY_TOPIC_SEGMENT', message: 'Topic contains an empty segment' };
  for (const extra of [{message:'private'}, {stack:['/private/path']}, {source:'src/secret.rs',line:9}, {logs:'private'}]) {
    const error = {...diagnostic,...extra};
    assert.equal(await send({...report,error}),400);
    assert.equal((await local(owner,'preview',{code,diagnostic:error})).status,400);
  }
  assert.equal(await send({...report,user_description:'x'.repeat(501)}),400);
  assert.deepEqual(await readdir(dir), []);
  assert.equal(await send(report), 204);
  const [file] = await readdir(dir);
  assert.deepEqual(JSON.parse(await readFile(join(dir, file))), report);
  assert.equal((await fetch(`${url}/${file}`)).status, 404);
  const detailed = {...report,error:diagnostic,user_description:'x'.repeat(500)};
  assert.equal(await send(detailed),204);
  const second = (await readdir(dir)).find(name => name !== file);
  assert.deepEqual(JSON.parse(await readFile(join(dir,second))),detailed);
  for (const version of ['0.1.0-dev', '0.1.0-rc.1', '0.1.0-rc.12', '0.1.0']) {
    assert.equal(await send({ ...report, version }), 204);
  }
  await rm(dir, { recursive: true });
  assert.equal(await send(report), 503);
  console.log('passed: reviewed reports, scoped access, terminal consent, private write-only storage and failed delivery');
} finally {
  server.close();
  await workspace.close();
  await rm(dir, { recursive: true, force: true });
}
