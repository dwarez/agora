import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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

const host = execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: (.+)$/m)[1];
const graph = new Set(cargo('tree', '--target', host, '--edges', 'normal,no-proc-macro', '--prefix', 'none')
  .trim().split('\n').slice(1).map(line => line.replace(/ \(\*\)$/, '')));
const metadata = JSON.parse(cargo('metadata', '--format-version', '1', '--filter-platform', host));
const crates = graph.size;
for (const { name, version, manifest_path } of metadata.packages) {
  const key = `${name} v${version}`;
  if (!graph.delete(key)) continue;
  const dir = dirname(manifest_path);
  collect(key, dir);
  if (name === 'ring') {
    for (const sub of ['src/polyfill/once_cell', 'third_party/fiat']) collect(`${key} ${sub}`, join(dir, sub));
  }
  if (name === 'futures-channel' || name === 'tracing-subscriber') {
    const path = name === 'futures-channel' ? 'src/mpsc/queue.rs' : 'src/fmt/time/datetime.rs';
    const header = read(join(dir, path)).match(/^(?:\/\*[^]*?\*\/|(?:\/\/[^\n]*\n)+)/)?.[0];
    assert(header?.includes('Copyright') && header.includes('WARRANT'), `Review ${key} inline terms`);
    include(key, path, header);
  }
}
assert.deepEqual([...graph], [], 'Unresolved Cargo dependencies');
const web = join(root, 'web');
for (const [path, pkg] of Object.entries(JSON.parse(read(join(web, 'package-lock.json'))).packages)) {
  if (!path || (pkg.dev && !['node_modules/vite', 'node_modules/rolldown'].includes(path))) continue;
  const dir = join(web, path);
  const actual = JSON.parse(read(join(dir, 'package.json')));
  assert.equal(actual.version, pkg.version, `Reinstall locked dashboard packages: ${path}`);
  collect(`${actual.name} ${actual.version}`, dir);
}
include('Departure Mono', 'OFL-1.1', read(join(web, 'public/DepartureMono-LICENSE.txt')));
const text = [...notices].map(([license, sources]) => `${sources.sort().join('\n')}\n\n${license}\n`).sort().join('\n--------\n\n');
const paths = new Map([
  [homedir(), '/builder'],
  [process.env.CARGO_HOME || join(homedir(), '.cargo'), '/cargo'],
  [process.env.RUSTUP_HOME || join(homedir(), '.rustup'), '/rustup'],
  [resolve(root), '/workspace'],
]);
const rustflags = process.env.CARGO_ENCODED_RUSTFLAGS?.split('\x1f') ??
  (process.env.RUSTFLAGS ?? '').split(/\s+/).filter(Boolean);
for (const [path, replacement] of paths) rustflags.push(`--remap-path-prefix=${path}=${replacement}`);
const build = join(root, 'target/preview');
execFileSync('cargo', ['build', '--locked', '--release', '--target-dir', build, '--bin', 'agora'], {
  cwd: root, stdio: 'inherit', env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: rustflags.join('\x1f') },
});
const binary = readFileSync(join(build, 'release/agora'));
for (const path of paths.keys()) {
  assert(!binary.includes(`${path}/`) && !text.includes(`${path}/`), 'Local build path in preview');
}
const stage = mkdtempSync(join(tmpdir(), 'agora-preview-'));
try {
  const archive = `agora-${target}.tar.gz`;
  writeFileSync(join(stage, 'agora'), binary, { mode: 0o755 });
  writeFileSync(join(stage, 'THIRD-PARTY-NOTICES.txt'), text);
  execFileSync('tar', ['-czf', join(output, archive), '-C', stage, 'agora', 'THIRD-PARTY-NOTICES.txt'], {
    env: { ...process.env, COPYFILE_DISABLE: '1' },
  });
  const checksum = createHash('sha256').update(readFileSync(join(output, archive))).digest('hex');
  writeFileSync(join(output, 'SHA256SUMS'), `${checksum}  ${archive}\n`);
  console.log(`${checksum}  ${archive} (${crates} Rust runtime packages)`);
} finally {
  rmSync(stage, { recursive: true, force: true });
}
