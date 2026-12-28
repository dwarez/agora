import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { mkdir, rename, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { service } from './service.mjs';

const binary = resolve(process.argv[2]);
const workspace = await service(binary);
const root = realpathSync(workspace.home);
const vault = join(root, 'vault');
const cli = (...args) => JSON.parse(execFileSync(binary, args, {
  env: { HOME: root, AGORA_HOME: root, AGORA_URL: workspace.url, PATH: '' },
  cwd: root, timeout: 10000, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe'],
}));
const memory = (...args) => cli('memory', ...args);
try {
  await mkdir(vault);
  const projects = ['client', 'client-tools'];
  for (const project of projects) {
    const path = join(root, project);
    await mkdir(path);
    await writeFile(join(vault, `${project}.md`), `---\npaths: [${path}]\nrepos: [org/${project}]\n---\n${project} uses the reviewed artifact.\n`);
  }
  await writeFile(join(vault, 'Long.md'), 'Details\n'.repeat(25000) + 'Cited appendix.\n');
  const plan = ['import', vault, '--collection', 'personal'];
  const preview = memory(...plan);
  assert.deepEqual(memory('search').items, []);
  assert.equal(preview.items.length, 3);
  memory(...plan, '--apply', preview.digest);
  assert(memory(...plan).items.every(item => item.action === 'unchanged'));
  const route = path => memory('route', path, '--collection', 'personal');
  const first = route(join(root, projects[0])).matches[0];
  const second = route(join(root, projects[1])).matches[0];
  assert.equal(first.path, 'client.md');
  assert.equal(second.path, 'client-tools.md');
  assert.equal(memory('route', root, '--collection', 'personal', '--repo', 'org/client').matches[0].id, first.id);
  await writeFile(join(vault, 'Duplicate.md'), `---\npaths: [${join(root, projects[0])}]\n---\nAlternative`);
  memory(...plan, '--apply', memory(...plan).digest);
  assert.equal(route(join(root, projects[0])).ambiguous, true);
  const changed = memory('save', second.path, 'Use the corrected artifact.', '--id', second.id, '--expected', '1');
  assert.equal(changed.revision, 2);
  await rename(vault, join(root, 'disconnected'));
  const logged = cli('--nonce', 'sync-nightly', 'memory', 'log', 'Check the review', '--day', '2026-12-29', '--status', 'open', '--source', `agora:memory:${changed.id}:2`);
  await workspace.restart();
  assert.equal(memory('get', route(join(root, projects[1])).matches[0].id).body, 'Use the corrected artifact.');
  assert.equal(memory('search', 'appendix').items[0].path, 'Long.md');
  const prompt = 'Who owns the cited appendix?';
  assert.deepEqual(memory('search', prompt).items, []);
  const lead = memory('search', prompt, '--brief', '--related', '--collection', 'personal').items[0];
  assert.match(lead.reason, /^Partial/);
  assert(!('meta' in lead));
  assert.equal(memory('get', lead.id, '--revision', String(lead.revision)).path, 'Long.md');
  assert.equal(memory('search', '--day', '2026-12-29', '--status', 'open').items[0].id, logged.id);
  const privateDoc = memory('save', 'Policy.md', 'Confirm before publishing.', '--kind', 'policy');
  memory('save', 'Policy.md', 'Ask before any external write.', '--kind', 'policy', '--id', privateDoc.id, '--expected', '1');
  assert.throws(() => memory('run', '--policy', `${privateDoc.id}@1`), e => e.stderr.includes('superseded'));
  assert.throws(() => memory('run', '--policy', `${changed.id}@2`), e => e.stderr.includes('owner policy'));
  const exported = join(root, 'exit');
  const report = memory('export', exported);
  assert.equal(report.counts.documents, 6);
  assert.deepEqual(memory('verify', exported).counts, report.counts);
  console.log('passed: reviewed private import, project routing and ambiguity, long document, disconnected restart, journal, stale policy refusal and export');
} finally {
  await workspace.close();
}
