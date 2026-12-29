import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { createHash } from 'node:crypto';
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
  const audit = memory('audit', '--collection', 'personal');
  const current = audit.items.find(item => item.path === second.path);
  assert.equal(current.sha256, createHash('sha256').update('Use the corrected artifact.').digest('hex'));
  assert.equal(current.revision, 2);
  assert(!JSON.stringify(audit).includes('corrected artifact'));
  assert(!audit.items.some(item => item.path === logged.path));
  assert.throws(() => cli('--thread', 'other', 'memory', 'audit', '--collection', 'personal'), e => e.stderr.includes('owner shell'));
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
  const briefing = (where, policy) => memory('route', where, '--collection', 'personal', '--policy', policy);
  assert.throws(() => briefing(join(root, projects[0]), `${privateDoc.id}@1`), /exactly one/);
  assert.throws(() => briefing(root, `${privateDoc.id}@1`), /exactly one/);
  assert.throws(() => briefing(join(root, projects[1]), `${changed.id}@2`), /owner policy/);
  const approved = briefing(join(root, projects[1]), `${privateDoc.id}@1`);
  assert.equal(approved.rules, 'Confirm before publishing.');
  assert(!JSON.stringify(approved).includes('corrected artifact'));
  assert(!('rules' in route(join(root, projects[1]))));
  const local = (args, env = {}, input) => JSON.parse(execFileSync(binary, args, {
    env: { HOME: root, AGORA_HOME: root, AGORA_URL: workspace.url, PATH: '', ...env },
    cwd: root, timeout: 5000, input, encoding: 'utf8', stdio: ['pipe', 'pipe', 'pipe'],
  }));
  const child = { AGORA_LAUNCHED: '1' };
  const denied = e => e.stderr.includes('owner CLI');
  assert.throws(() => local(['memory', 'delete', changed.id, '--expected', '2'], child), denied);
  assert.throws(() => local(['--url', workspace.url, 'snapshot'], child), denied);
  assert.throws(() => local(['memory', ...plan], child), denied);
  const grant = request => local(['memory', 'resolve'], { AGORA_URL: 'http://127.0.0.1:0' },
    JSON.stringify({ policy: `${privateDoc.id}@1`, collection: 'personal', request }));
  const get = ({ id, revision }, offset) => grant({ op: 'get', id, revision, offset });
  assert.equal(grant({ op: 'search', query: 'artifact' }).items.find(i => i.id === second.id).revision, 2);
  assert.equal(get(changed).body, 'Use the corrected artifact.');
  const privateThread = (await workspace.call(workspace.owner, 'create_thread', { title: 'Unrelated' })).id;
  await workspace.call(workspace.owner, 'memory_save', {
    thread: privateThread, path: second.path, kind: 'note', body: 'Which artifact should we choose? Never expose this sentinel.',
  });
  const candidates = grant({ op: 'search', query: 'Which artifact should we choose?', question: true });
  assert(candidates.passages && candidates.warning.includes('abstain'));
  assert(!JSON.stringify(candidates).includes('sentinel'));
  assert.equal(candidates.items.find(i => i.id === changed.id).snippet, 'Use the corrected artifact.');
  assert(!candidates.items.some(i => i.id === logged.id || i.id === privateDoc.id));
  assert.deepEqual(grant({ op: 'search', question: true, query: 'Who can publish?' }).items, []);
  assert.deepEqual(grant({ op: 'search', question: true, query: 'When is the nightly sync?' }).items, []);
  assert.equal(get(lead, 200000).body, 'Cited appendix.\n');
  assert.equal(get(lead).next, 2000);
  const focus = ({ id, revision }, terms) => grant({ op: 'get', id, revision, focus: terms });
  assert.equal(focus(lead, ['details', 'CITED', 'appendix']).excerpts[0].line, 25001);
  assert.deepEqual(focus(lead, ['absent']).excerpts, []);
  assert.throws(() => focus(lead, []), /nonempty terms/);
  const extended = 'İ'.repeat(900) + 'Ωmega result' + '星'.repeat(800);
  const updated = memory('save', second.path, extended, '--id', second.id, '--expected', '2');
  const match = focus(updated, ['ωmega']).excerpts[0];
  assert(match.truncated && match.text.includes('Ωmega result') && extended.includes(match.text));
  assert.equal([...match.text].length, 640);
  for (const outside of [logged, privateDoc, second]) {
    assert.throws(() => get(outside), e => e.stderr.includes('No current text'));
    assert.throws(() => focus(outside, ['test']), e => e.stderr.includes('No current text'));
  }
  assert.throws(() => grant({ op: 'search', query: '', collection: '' }), e => e.stderr.includes('Invalid private'));
  const record = (request, journal = true) => local(['memory', 'record'], { AGORA_URL: 'http://127.0.0.1:0' },
    JSON.stringify({ policy: `${privateDoc.id}@1`, collection: 'personal', journal, request }));
  const entry = { id: updated.id, revision: updated.revision, key: 'trial-1', body: 'Reviewed the API.', status: 'done' };
  assert.throws(() => record(entry, false), /Journal grant required/);
  assert.throws(() => record({ ...entry, revision: 1 }), /No current text/);
  assert.throws(() => record({ ...entry, id: privateDoc.id, revision: 1 }), /No current text/);
  const receipt = record({ ...entry, next: '' });
  assert.deepEqual(record(entry), receipt);
  assert.throws(() => record({ ...entry, body: 'Different' }), /Nonce reused/);
  const day = memory('get', receipt.id);
  assert.equal(day.collection, '');
  assert.equal(day.thread, null);
  assert.equal(day.meta.entries.at(-1).source, `agora:memory:${updated.id}:${updated.revision}`);
  assert.equal(day.body.split('Reviewed the API.').length, 2);
  const recall = (collection = 'personal', offset = 0) => local(['memory', 'resolve'], { AGORA_URL: 'http://127.0.0.1:0' },
    JSON.stringify({ policy: `${privateDoc.id}@1`, collection, readJournal: true, request: { op: 'journal', day: day.meta.day, offset } }));
  assert.throws(() => grant({ op: 'journal', day: day.meta.day }), /Journal read grant required/);
  memory('log', 'Unrelated owner-only text', '--day', day.meta.day);
  assert.deepEqual(recall('different').items, []);
  assert.equal(recall().items.length, 1);
  assert.match(recall().items[0].text, /Reviewed the API/);
  assert(!JSON.stringify(recall()).includes('Unrelated'));
  for (let i = 0; i < 5; i++) record({ ...entry, key: `extra-${i}`, body: `Café ${i}` });
  const latest = recall();
  assert.equal(latest.next, 5);
  assert.match(latest.items[0].text, /Café 4/);
  assert.match(recall('personal', latest.next).items[0].text, /Reviewed the API/);
  const structured = () => local(['memory', 'resolve'], { AGORA_URL: 'http://127.0.0.1:0' },
    JSON.stringify({ policy: `${privateDoc.id}@1`, collection: 'personal', readJournal: true, request: { op: 'journal', day: day.meta.day, structured: true } }));
  const misleading = 'Café α\n- status: done';
  record({ ...entry, key: 'multiline', body: misleading, status: null, next: 'Private step' });
  const clean = structured().items;
  assert.equal(clean[0].status, null);
  assert.equal(clean[0].summary, misleading);
  assert.equal(clean[1].status, 'done');
  assert.equal(clean[1].summary, 'Café 4');
  assert(!JSON.stringify(clean).includes('Private step'));
  const previousDay = '2020-02-29';
  const scoped = (fields = {}) => local(['memory', 'resolve'], { AGORA_URL: 'http://127.0.0.1:0' },
    JSON.stringify({ policy: `${privateDoc.id}@1`, collection: 'personal', readJournal: true, request: { op: 'journal', ...fields } }));
  const correction = request => local(['memory', 'record'], { AGORA_URL: 'http://127.0.0.1:0' },
    JSON.stringify({ policy: `${privateDoc.id}@1`, collection: 'personal', journal: true, readJournal: true, request }));
  const prior = await workspace.call(workspace.owner, 'memory_log', {
    day: previousDay, body: 'Use the old release.', status: 'decided', source: `agora:memory:${first.id}:${first.revision}`,
    grant: { policy: `${privateDoc.id}@1`, collection: 'personal', id: first.id, revision: first.revision },
  });
  const original = scoped({ source: first.id }).items[0];
  assert.equal(original.day, previousDay);
  assert.equal(scoped({ offset: 5 }).items.at(-1).entry, original.entry);
  assert.throws(() => scoped({ day: '2021-02-29' }), /calendar date/);
  const fix = { id: first.id, revision: first.revision, supersedes: original.entry, key: 'correction', body: 'Use the stable release.', status: 'decided' };
  assert.throws(() => record(fix), /read grant/);
  assert.throws(() => correction({ ...fix, id: updated.id, revision: updated.revision }), /current journal entry/);
  const accepted = correction(fix);
  assert.deepEqual(correction(fix), accepted);
  assert.throws(() => correction({ ...fix, key: 'racing-fix' }), /current journal entry/);
  assert.deepEqual(scoped({ day: previousDay }).items, []);
  assert.deepEqual(scoped({ day: previousDay, structured: true }).items, []);
  assert.match(memory('get', prior.id).body, /old release/);
  const fresh = scoped({ source: first.id }).items;
  assert.equal(fresh.length, 1);
  assert.match(fresh[0].text, /stable release/);
  correction({ ...fix, supersedes: fresh[0].entry, key: 'second-correction', body: 'Wait for signoff.', status: 'blocked' });
  assert.equal(scoped({ source: first.id }).items.length, 1);
  assert.equal(structured().items[0].summary, 'Wait for signoff.');
  assert(!JSON.stringify(scoped({ source: first.id })).includes('release'));
  assert.equal(get(first).revision, first.revision);
  const revised = memory('get', day.id);
  memory('save', day.path, revised.body.replace('Café 4', 'Secret'), '--kind', 'journal', '--id', day.id, '--expected', String(revised.revision));
  assert.throws(() => recall(), /Journal changed outside append/);
  assert.throws(structured, /Journal changed outside append/);
  memory('save', 'Policy.md', 'Ask before any external write.', '--kind', 'policy', '--id', privateDoc.id, '--expected', '1');
  assert.throws(() => get(changed), e => e.stderr.includes('policy changed'));
  assert.throws(() => focus(updated, ['result']), e => e.stderr.includes('policy changed'));
  assert.throws(() => grant({ op: 'search', query: 'artifact', question: true }), /policy changed/);
  assert.throws(() => record({ ...entry, key: 'trial-2' }), /policy changed/);
  assert.throws(() => recall(), /policy changed/);
  assert.throws(() => memory('run', '--policy', `${privateDoc.id}@1`), e => e.stderr.includes('superseded'));
  assert.throws(() => briefing(join(root, projects[1]), `${privateDoc.id}@1`), /superseded/);
  assert.throws(() => memory('run', '--policy', `${changed.id}@2`), e => e.stderr.includes('owner policy'));
  memory('log', 'Check the disputed release\nbefore deployment.', '--day', '2026-12-29', '--status', 'blocked', '--source', 'Überprüfung: Build', '--owner', 'Review', '--next', 'Inspect failure');
  memory('log', 'Another update', '--day', '2026-12-29', '--status', 'done', '--source', 'unrelated');
  const filter = ['search', '--day', '2026-12-29', '--status', 'blocked'];
  const hit = memory(...filter, '--source', 'überprüfung').items[0];
  assert.equal(hit.entry.owner, 'Review');
  assert.equal(hit.entry.next, 'Inspect failure');
  assert.match(hit.snippet, /^- \[owner\] Check the disputed release\n  before deployment\./);
  assert(!hit.snippet.includes('Another update'));
  assert.equal(memory(...filter, '--brief').items[0].snippet, hit.snippet);
  assert.equal(memory(...filter, '--source', 'unrelated').items.length, 0);
  const exported = join(root, 'exit');
  const report = memory('export', exported);
  assert.equal(report.counts.documents, 6 + new Set([logged.id, receipt.id, prior.id]).size);
  assert.deepEqual(memory('verify', exported).counts, report.counts);
  const nested = join(root, 'nested');
  await mkdir(join(nested, 'Engineering', 'API'), { recursive: true });
  await mkdir(join(nested, 'Engine'));
  await writeFile(join(nested, 'Engineering', 'Engineering.md'), 'Private area overview.');
  await writeFile(join(nested, 'Engineering', 'API', 'API.md'), 'Private service overview.');
  await writeFile(join(nested, 'Engine', 'Engine.md'), 'Unrelated prefix.');
  await writeFile(join(nested, 'Engineering', 'API', 'Project.md'), '---\nrepos: [org/api]\n---\nLeaf');
  const group = ['import', nested, '--collection', 'nested'];
  const select = () => memory('route', root, '--repo', 'org/api', '--collection', 'nested');
  memory(...group, '--apply', memory(...group).digest);
  const initial = select();
  assert.deepEqual(initial.guides.map(g => g.path), ['Engineering/Engineering.md', 'Engineering/API/API.md']);
  assert(!JSON.stringify(initial).includes('Private'));
  const parent = initial.guides[1];
  memory('save', parent.path, 'Revised service overview.', '--kind', 'guide', '--id', parent.id, '--expected', '1');
  assert.equal(select().guides[1].revision, 2);
  assert.deepEqual(route(root).guides, []);
  memory('delete', parent.id, '--expected', '2');
  assert.deepEqual(select().guides, [initial.guides[0]]);
  const offline = { AGORA_URL: 'http://127.0.0.1:0' };
  const author = (...args) => local(['memory', 'save', ...args, '--collection', 'scratch'], offline);
  const draft = ['Scratch.md', 'First decision', '--kind', 'decision', '--meta', JSON.stringify({ paths: [root] })];
  const create = ['--nonce', 'scratch-note', 'memory', 'save', ...draft, '--collection', 'scratch'];
  const saved = local(create, offline);
  assert.deepEqual(local(create, offline), saved);
  assert.throws(() => local(create, child), denied);
  assert.throws(() => author(...draft), /already tracked/);
  const scratch = dir => local(['memory', 'route', dir, '--collection', 'scratch'], offline).matches;
  assert.equal(scratch(root)[0].id, saved.id);
  assert.throws(() => local(['memory', 'save', ...draft, '--id', saved.id, '--expected', '1', '--collection', 'personal'], offline), /collection/);
  const revisedNote = author('Scratch.md', 'Second decision', '--kind', 'decision', '--id', saved.id, '--expected', '1', '--meta', JSON.stringify({ paths: [nested] }));
  assert.deepEqual(scratch(root), []);
  assert.equal(scratch(nested)[0].revision, 2);
  assert.equal(memory('get', saved.id).body, 'Second decision');
  const readScratch = collection => local(['memory', 'resolve'], offline, JSON.stringify({
    policy: `${privateDoc.id}@2`, collection, request: { op: 'get', id: revisedNote.id, revision: 2 },
  }));
  assert.throws(() => readScratch('personal'), /No current text/);
  assert.equal(readScratch('scratch').body, 'Second decision');
  const amend = (edit, before, after, options = {}) => local(['memory', 'amend'], offline, JSON.stringify({
    policy: `${privateDoc.id}@2`, collection: 'scratch', edit, ...options, request: { before, after, id: first.id },
  }));
  assert.throws(() => amend(null, 'Second', 'New'), /edit grant/);
  assert.throws(() => amend(revisedNote, 'Second', 'New', { policy: `${privateDoc.id}@1` }), /policy changed/);
  assert.throws(() => amend(revisedNote, 'Second', 'New', { collection: 'personal' }), /collection/);
  assert.throws(() => amend(first, 'uses', 'used', { collection: 'personal' }), /SQL-native/);
  assert.throws(() => amend(saved, 'First', 'New'), /changed/);
  assert.throws(() => amend(revisedNote, 'absent', 'New'), /unique exact/);
  assert.throws(() => amend(revisedNote, 'e', 'New'), /unique exact/);
  assert.throws(() => amend(revisedNote, '', 'New'), /nonempty/);
  assert.throws(() => amend(revisedNote, 'Second', 'Second'), /Expected a change/);
  assert.throws(() => amend(revisedNote, 'Second', 'Ω'.repeat(2049)), /4096/);
  const retryPatch = () => amend(revisedNote, 'Second', 'Reviewed [[Σ]]');
  const specialist = memory('save', 'Project policy', 'Review the migration before touching storage.', '--kind', 'policy');
  const basePin = `${privateDoc.id}@2`;
  const extraPin = `${specialist.id}@1`;
  const composite = `${basePin},${extraPin}`;
  const review = ['route', nested, '--collection', 'scratch', '--policy', basePin, '--specialist'];
  assert.equal(memory(...review, extraPin).rules, 'Ask before any external write.\n\nReview the migration before touching storage.');
  assert.throws(() => memory(...review, basePin), /distinct specialist/);
  assert.throws(() => memory(...review, `${revisedNote.id}@2`), /owner policy/);
  const run = ['run', '--policy', basePin, '--specialist', extraPin, '--collection', 'scratch'];
  assert.throws(() => memory(...run), /allow-read/);
  assert.throws(() => memory(...run, '--allow-read'), /matching project/);
  const specialistRead = policy => local(['memory', 'resolve'], offline, JSON.stringify({
    policy, collection: 'scratch', request: { op: 'get', id: revisedNote.id, revision: 2 },
  }));
  assert.equal(specialistRead(composite).body, 'Second decision');
  assert.throws(() => specialistRead(`${privateDoc.id}@1,${extraPin}`), /policy changed/);
  assert.throws(() => specialistRead(`${composite},${extraPin}`), /at most one/);
  memory('save', 'Project policy', 'Review compatibility first.', '--kind', 'policy', '--id', specialist.id, '--expected', '1');
  assert.throws(() => memory(...review, extraPin), /superseded/);
  assert.throws(() => memory(...run, '--allow-read'), /superseded/);
  assert.throws(() => specialistRead(composite), /policy changed/);
  assert.throws(() => amend(revisedNote, 'Second', 'New', { policy: composite }), /policy changed/);
  assert.throws(() => local(['memory', 'record'], offline, JSON.stringify({
    policy: composite, collection: 'scratch', journal: true, request: { ...entry, key: 'stale-specialist' },
  })), /policy changed/);
  assert.equal(specialistRead(basePin).body, 'Second decision');
  const patched = retryPatch();
  assert.equal(patched.revision, 3);
  assert.deepEqual(retryPatch(), patched);
  assert.throws(() => amend(revisedNote, 'Second', 'Third'), /Nonce reused/);
  assert.equal(memory('get', saved.id, '--revision', '2').body, 'Second decision');
  assert.equal(memory('get', saved.id).body, 'Reviewed [[Σ]] decision');
  assert.equal(memory('search', '--collection', 'scratch', '--backlink', 'Σ').items[0].revision, 3);
  assert.equal(scratch(nested)[0].revision, 3);
  assert.throws(() => local(['memory','run','--policy',`${privateDoc.id}@2`,'--collection','scratch','--allow-read','--edit-note',`${saved.id}@3`], offline), /No matching project/);
  assert.throws(() => author(...draft, '--id', saved.id, '--expected', '1'), /changed/);
  const adopt = (doc, collection = 'nested', env = offline) => local([
    'memory', 'adopt', doc.id, '--expected', String(doc.revision), '--collection', collection,
  ], env);
  const leaf = initial.matches[0];
  assert.throws(() => adopt(leaf, 'other'), /collection/);
  assert.throws(() => adopt(leaf, 'nested', child), denied);
  assert.throws(() => adopt(initial.guides[0]), /imported project/);
  assert.throws(() => adopt(patched, 'scratch'), /imported project/);
  const disconnected = join(root, 'detached');
  await rename(nested, disconnected);
  const adopted = adopt(leaf);
  assert.equal(adopted.id, leaf.id);
  assert.throws(() => adopt(leaf), /changed/);
  assert.throws(() => adopt(adopted), /imported project/);
  const importedBody = memory('get', leaf.id, '--revision', '1').body;
  assert.equal(memory('get', leaf.id).body, importedBody);
  assert.equal(select().matches[0].revision, 2);
  assert.throws(() => amend(adopted, 'org/api', 'org/other', { collection: 'nested' }), /frontmatter/);
  const correctedLeaf = amend(adopted, 'Leaf', 'Corrected project', { collection: 'nested' });
  assert.equal(correctedLeaf.revision, 3);
  assert.equal(select().matches[0].id, leaf.id);
  assert.equal(memory('get', leaf.id).body, importedBody.replace('Leaf', 'Corrected project'));
  await rename(disconnected, nested);
  const action = () => memory(...group).items.find(x => x.path === leaf.path).action;
  assert.equal(action(), 'local');
  const moved = 'Engineering/API/Native.md';
  local(['memory', 'save', moved, 'Owned by SQL', '--id', leaf.id, '--expected', '3', '--collection', 'nested'], offline);
  assert.throws(() => local(['memory','save',leaf.path,'Another','--collection','nested'], offline), /already tracked/);
  await writeFile(join(nested, leaf.path), 'Changed upstream');
  assert.equal(action(), 'conflict');
  assert.throws(() => memory(...group, '--apply', memory(...group).digest), /Resolve local changes/);
  assert.equal(memory('get', leaf.id).body, 'Owned by SQL');
  assert.equal(memory('get', leaf.id, '--revision', '1').body, importedBody);
  local(['memory', 'save', leaf.path, 'Moved back', '--id', leaf.id, '--expected', '4', '--collection', 'nested'], offline);
  const rollback = [...group, '--take-source', leaf.path];
  memory(...rollback, '--apply', memory(...rollback).digest);
  assert.equal(memory('get', leaf.id).body, 'Changed upstream');
  assert.equal(memory('get', leaf.id, '--revision', '5').body, 'Moved back');
  assert.throws(() => amend({ id: leaf.id, revision: 6 }, 'Changed', 'Local', { collection: 'nested' }), /SQL-native/);
  console.log('passed: reviewed private import, project routing and ambiguity, long document, disconnected restart, journal, stale policy refusal and export');
} finally {
  await workspace.close();
}
