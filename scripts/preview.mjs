import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, closeSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const target = { 'darwin-arm64': 'macos-arm64', 'linux-x64': 'linux-x86_64' }[`${process.platform}-${process.arch}`];
assert(target && process.argv.length === 3, 'Usage: node scripts/preview.mjs EMPTY_DESTINATION on Apple Silicon or Linux x86-64');
const output = resolve(process.argv[2]);
assert.deepEqual(readdirSync(output), [], 'Use an empty output directory');
const cargo = (command, ...args) => execFileSync('cargo', [command, '--locked', '--offline', ...args], {
  cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024,
});
const read = path => readFileSync(path, 'utf8');
const notices = new Map();
function include(component, file, text) {
  text = text.trim();
  assert(text && !text.includes('\0'), `Invalid notice: ${component}/${file}`);
  if (!notices.has(text)) notices.set(text, []);
  notices.get(text).push(`${component}: ${file}`);
}
function collect(name, dir) {
  const entries = readdirSync(dir, { withFileTypes: true });
  const files = entries.filter(entry => entry.isFile() &&
    /^(?:COPYING|COPYRIGHT|UNLICENSE|NOTICE|(?:THIRD-PARTY-)?LICEN[SC]E)(?:[-.].*)?$/i.test(entry.name)).map(entry => entry.name);
  if (entries.some(entry => entry.name === 'LICENSES' && entry.isDirectory())) {
    for (const file of readdirSync(join(dir, 'LICENSES'))) files.push(`LICENSES/${file}`);
  }
  assert(files.length, `Review missing license for ${name}`);
  for (const file of files.sort()) include(name, file, read(join(dir, file)));
}

function collectInline(component, dir) {
  const grant = /permission is hereby granted|permission to use, copy|redistribution and use in source|all copies or substantial portions/i;
  for (const file of readdirSync(dir, { recursive: true })) {
    if (!/\.(?:rs|c|h|inl|s|asm)$/i.test(file)) continue;
    const source = read(join(dir, file));
    if (!grant.test(source)) continue;
    let found = false;
    for (const [block] of source.matchAll(/^\/\*[^]*?\*\/|^(?:\/\/[^\n]*\n)+/gm)) {
      if (!/copyright/i.test(block) || !grant.test(block)) continue;
      include(component, file, block);
      found = true;
    }
    assert(found, `Review unrecognized inline terms: ${component}/${file}`);
  }
}

const sysroot = execFileSync('rustc', ['--print', 'sysroot'], { cwd: root, encoding: 'utf8' }).trim();
const library = read(join(sysroot, 'share/doc/rust/COPYRIGHT-library.html'));
assert(library.includes('The Rust Standard Library'), 'Review the Rust library notices');
const version = execFileSync('rustc', ['-vV'], { cwd: root, encoding: 'utf8' });
const host = version.match(/^host: (.+)$/m)[1];
const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
const revision = git('rev-parse', 'HEAD');
const modified = git('status', '--porcelain') !== '';
const buildInfo = [
  `Source: ${revision}${modified ? ' (modified checkout)' : ''}`,
  ...(process.platform === 'darwin' ? [
    execFileSync('xcrun', ['swiftc', '--version'], { encoding: 'utf8' }).split('\n')[0],
    `macOS SDK ${execFileSync('xcrun', ['--sdk', 'macosx', '--show-sdk-version'], { encoding: 'utf8' }).trim()}`,
  ] : []),
  `Target: ${host}`, version.split('\n')[0], `Node.js ${process.version}`,
  `npm ${execFileSync('npm', ['--version'], { cwd: root, encoding: 'utf8' }).trim()}`,
].join('\n') + '\n';
const graph = new Set(cargo('tree', '--target', host, '--edges', 'normal,no-proc-macro', '--prefix', 'none')
  .trim().split('\n').slice(1).map(line => line.replace(/ \(\*\)$/, '')));
const metadata = JSON.parse(cargo('metadata', '--format-version', '1', '--filter-platform', host));
const crates = graph.size;
const inventory = [];
for (const { name, version, manifest_path, license } of metadata.packages) {
  const key = `${name} v${version}`;
  if (!graph.delete(key)) continue;
  assert(license, `Review missing license declaration for ${key}`);
  inventory.push(`${key}: ${license}`);
  const dir = dirname(manifest_path);
  collect(key, dir);
  if (name === 'ring') {
    for (const sub of ['src/polyfill/once_cell', 'third_party/fiat']) collect(`${key} ${sub}`, join(dir, sub));
  }
  collectInline(key, dir);
}
assert.deepEqual([...graph], [], 'Unresolved Cargo dependencies');
const web = join(root, 'web');
for (const [path, pkg] of Object.entries(JSON.parse(read(join(web, 'package-lock.json'))).packages)) {
  if (!path || (pkg.dev && !['node_modules/vite', 'node_modules/rolldown'].includes(path))) continue;
  const dir = join(web, path);
  const actual = JSON.parse(read(join(dir, 'package.json')));
  assert.equal(actual.version, pkg.version, `Reinstall locked dashboard packages: ${path}`);
  assert(pkg.license && actual.license === pkg.license, `Review dashboard license for ${path}`);
  inventory.push(`${actual.name} ${actual.version}: ${pkg.license}`);
  collect(`${actual.name} ${actual.version}`, dir);
}
include('Departure Mono', 'OFL-1.1', read(join(web, 'public/DepartureMono-LICENSE.txt')));
include('QR Code generator', 'MIT', read(join(web, 'public/qrcodegen-LICENSE.txt')));
const text = [
  'Declared licenses of runtime packages and dashboard build helpers',
  ...inventory.sort(),
  'Departure Mono 1.500 (modified web font): OFL-1.1, https://github.com/rektdeckard/departure-mono/releases/tag/v1.500',
  `Font SHA-256: ${createHash('sha256').update(readFileSync(join(web, 'src/assets/departure-mono.woff2'))).digest('hex')}`,
  'SQLite (bundled by libsqlite3-sys): public domain, https://sqlite.org/copyright.html',
  'Rust standard library: see COPYRIGHT-library.html',
  '',
  ...[...notices].map(([license, sources]) => `${sources.sort().join('\n')}\n\n${license}\n`).sort(),
].join('\n');
const paths = new Map([
  [homedir(), '/builder'],
  [process.env.CARGO_HOME || join(homedir(), '.cargo'), '/cargo'],
  [process.env.RUSTUP_HOME || join(homedir(), '.rustup'), '/rustup'],
  [resolve(root), '/workspace'],
]);
const rustflags = process.env.CARGO_ENCODED_RUSTFLAGS?.split('\x1f') ??
  (process.env.RUSTFLAGS ?? '').split(/\s+/).filter(Boolean);
for (const [path, replacement] of paths) rustflags.push(`--remap-path-prefix=${path}=${replacement}`);
execFileSync('npm', ['run', 'build'], { cwd: web, stdio: 'inherit' });
const build = join(root, 'target/preview');
execFileSync('cargo', ['build', '--locked', '--offline', '--release', '--target-dir', build, '--bin', 'agora'], {
  cwd: root, stdio: 'inherit', env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: rustflags.join('\x1f') },
});
const binary = readFileSync(join(build, 'release/agora'));
for (const path of paths.keys()) {
  assert(!binary.includes(`${path}/`) && !text.includes(`${path}/`) && !library.includes(`${path}/`), 'Local build path in preview');
}
const stage = mkdtempSync(join(tmpdir(), 'agora-preview-'));
try {
  const archive = `agora-${target}.tar.gz`;
  const files = [];
  function add(name, data, mode = 0o644) {
    const file = join(stage, name);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, data);
    chmodSync(file, mode);
    utimesSync(file, 0, 0);
    files.push(name);
  }
  add('agora', binary, 0o755);
  if (process.platform === 'darwin') {
    const app = join(stage, 'Agora.app');
    execFileSync('/bin/bash', ['macos/build.sh', app], { cwd: root });
    add('macos/install.sh', readFileSync(join(root, 'macos/install.sh')), 0o755);
    for (const entry of readdirSync(app, { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const path = join(entry.parentPath, entry.name);
      const data = readFileSync(path);
      for (const prefix of paths.keys()) assert(!data.includes(`${prefix}/`), 'Local build path in menu');
      add(`macos/${path.slice(stage.length + 1)}`, data, entry.name === 'Agora' ? 0o755 : 0o644);
    }
    files.sort();
    execFileSync('codesign', ['--verify', '--strict', join(stage, 'macos/Agora.app')]);
  }
  add('THIRD-PARTY-NOTICES.txt', text);
  add('COPYRIGHT-library.html', library);
  add('BUILD.txt', buildInfo);
  for (const name of [
    'LICENSE', 'README.md', 'SECURITY.md', 'CONTRIBUTING.md', 'adapters/omp/README.md',
    'docs/README.md', 'docs/START.md', 'docs/WORKFLOWS.md', 'docs/INTEGRATIONS.md',
    'docs/CLI.md', 'docs/ARCHIVE.md', 'docs/BUDGET.md', 'docs/STATUS.md', 'docs/ROADMAP.md',
    'docs/images/inbox.png', 'docs/images/knowledge.png',
  ]) add(name, readFileSync(join(root, name)));
  const tar = '/usr/bin/tar';
  const owner = process.platform === 'darwin'
    ? ['--uid', '0', '--gid', '0', '--uname', 'root', '--gname', 'root']
    : ['--owner=0', '--group=0', '--numeric-owner'];
  const raw = join(stage, 'preview.tar');
  execFileSync(tar, ['-cf', raw, '--format=ustar', ...owner, '-C', stage, ...files], {
    env: { ...process.env, COPYFILE_DISABLE: '1' },
  });
  const fd = openSync(join(output, archive), 'wx');
  try {
    execFileSync('/usr/bin/gzip', ['-nc', raw], { stdio: ['ignore', fd, 'inherit'] });
  } finally {
    closeSync(fd);
  }
  const checksum = createHash('sha256').update(readFileSync(join(output, archive))).digest('hex');
  writeFileSync(join(output, 'SHA256SUMS'), `${checksum}  ${archive}\n`);
  console.log(`${checksum}  ${archive} (${crates} Rust runtime packages)`);
} finally {
  rmSync(stage, { recursive: true, force: true });
}
