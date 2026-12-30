#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { chmodSync, copyFileSync, linkSync, lstatSync, mkdirSync, mkdtempSync, renameSync, rmSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const root = fileURLToPath(new URL('../', import.meta.url));
const usage = `Usage: node scripts/install.mjs [options]
  --bin-dir DIR       Install the release binary in DIR (default: ~/.local/bin)
  --replace           Replace an existing binary, never a symlink
  --non-interactive   Skip questions; preserve HF access and send no report unless requested
  --hf                Enable explicit private Hub transfers for this OS user
  --no-hf             Disable Hub transfers for this OS user
  --telemetry         Send one install report to Hugging Face to improve Agora
  --no-telemetry      Skip that report
  --help              Show options

The report contains only Agora version, OS family and architecture. No user or device ID,
account, files, traces or activity history. Hugging Face sees the source IP. No tracking.`;

function run(command, args) {
  execFileSync(command, args, { cwd: root, stdio: ['ignore', 'inherit', 'inherit'] });
}

function build(destination, replace) {
  const [major, minor] = process.versions.node.split('.').map(Number);
  if (major < 22 || (major === 22 && minor < 12)) throw Error('Use Node.js 22.12 or newer.');
  run('cargo', ['--version']);
  run('npm', ['--prefix', 'web', 'ci', '--no-fund', '--no-audit']);
  run('npm', ['--prefix', 'web', 'run', 'build']);
  const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
  run('cargo', ['build', '--locked', '--release', '--bin', 'agora', '--target-dir', target]);
  const dir = dirname(destination);
  mkdirSync(dir, { recursive: true });
  const stage = mkdtempSync(join(dir, '.agora-'));
  try {
    const binary = join(stage, 'agora');
    copyFileSync(join(target, 'release', 'agora'), binary);
    chmodSync(binary, 0o755);
    const version = execFileSync(binary, ['--version'], { encoding: 'utf8' }).trim();
    if (!/^agora \d+\.\d+\.\d+(?:-[a-zA-Z0-9.-]+)?$/.test(version)) throw Error('Unexpected Agora version.');
    if (replace) renameSync(binary, destination);
    else linkSync(binary, destination);
    return version.slice('agora '.length);
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

export function installReport(version, env) {
  if (['DO_NOT_TRACK', 'HF_HUB_DISABLE_TELEMETRY', 'HF_HUB_OFFLINE'].some(key => /^(1|true|yes|on)$/i.test(env[key]?.trim()))) return;
  return new Request('https://huggingface.co/api/telemetry/agora/install', {
    method: 'HEAD', credentials: 'omit', redirect: 'error',
    headers: { 'User-Agent': `agora/${version}; os/${process.platform}; arch/${process.arch}` },
  });
}

async function install() {
  const { values: flags } = parseArgs({ options: {
    help: { type: 'boolean', short: 'h' }, 'bin-dir': { type: 'string' }, replace: { type: 'boolean' },
    'non-interactive': { type: 'boolean' }, hf: { type: 'boolean' }, 'no-hf': { type: 'boolean' },
    telemetry: { type: 'boolean' }, 'no-telemetry': { type: 'boolean' },
  } });
  if (flags.help) return console.log(usage);
  if (process.env.AGORA_TOKEN !== undefined || process.env.AGORA_LAUNCHED !== undefined) throw Error('Use an owner shell to install Agora.');
  for (const option of ['hf', 'telemetry']) {
    if (flags[option] && flags[`no-${option}`]) throw Error(`Choose either --${option} or --no-${option}.`);
  }
  const dir = resolve(flags['bin-dir'] ?? join(homedir(), '.local/bin'));
  const destination = join(dir, 'agora');
  const current = lstatSync(destination, { throwIfNoEntry: false });
  if (current && !current.isFile()) throw Error(`Refusing to replace ${destination}. Choose a different --bin-dir.`);
  const interactive = !flags['non-interactive'];
  if (interactive && !process.stdin.isTTY) throw Error('Use a terminal or pass --non-interactive.');
  console.log(`Build Agora from this checkout with npm and Cargo. Install to ${destination}.`);
  if (current && !flags.replace) throw Error('Already installed. Back up your workspace before upgrading with --replace.');
  const version = build(destination, Boolean(current));
  console.log(`Installed Agora ${version}. No service was started.`);
  const hf = action => JSON.parse(execFileSync(destination, ['hf', action], { encoding: 'utf8' })).enabled;
  const enabled = hf('status');
  const report = installReport(version, process.env);
  const terminal = interactive && createInterface({ input: process.stdin, output: process.stdout });
  async function ask(prompt, fallback) {
    if (!terminal) return fallback;
    for (;;) {
      const answer = (await terminal.question(`${prompt} ${fallback ? '[Y/n]' : '[y/N]'} `)).trim().toLowerCase();
      if (!answer) return fallback;
      if (['y', 'yes'].includes(answer)) return true;
      if (['n', 'no'].includes(answer)) return false;
      console.log('Enter yes or no.');
    }
  }
  let send = false;
  try {
    console.log('\nHugging Face integration covers private Bucket backups, recovery and reviewed trace uploads.\nIt applies to all your workspaces. No automatic sign-in or data transfer.');
    const allow = flags.hf || (!flags['no-hf'] && await ask(enabled ? 'Keep Hub transfers enabled?' : 'Enable Hub transfers?', enabled));
    if (allow !== enabled) hf(allow ? 'enable' : 'disable');
    console.log(`Hub access: ${allow ? 'on. Use hf auth login before transfers. Bucket backups also require age.' : 'off.'} Change with agora hf enable or agora hf disable.`);
    if (report && !flags['no-telemetry'] && (interactive || flags.telemetry)) {
      console.log(`\nOptional telemetry helps us improve Agora, not track users.\nOne report to Hugging Face: Agora ${version}, OS ${process.platform}, architecture ${process.arch}.\nNo personal details, user or device IDs, files, traces or activity history.\nHugging Face sees your source IP when it receives the request.`);
      send = flags.telemetry || await ask('Send this report once?', false);
    }
  } finally {
    if (terminal) terminal.close();
  }
  if (send) {
    const response = await fetch(report, { signal: AbortSignal.timeout(4000) }).catch(() => undefined);
    console.log(response?.ok ? 'Install report sent.' : 'Could not confirm delivery. No retry.');
  } else console.log('No install report sent.');
  if (!process.env.PATH?.split(':').includes(dir)) console.log(`Add ${dir} to PATH.`);
  console.log('Run agora serve, then agora open in another terminal.');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  install().catch(error => { console.error(error.message); process.exitCode = 1; });
}
