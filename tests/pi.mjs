import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {once} from 'node:events';
import {writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {stripVTControlCharacters} from 'node:util';
import {service} from './service.mjs';

const binary = resolve(process.argv[2]);
const workspace = await service(binary);
const {home, url, owner, call} = workspace;
const env = {HOME:home, PATH:process.env.PATH, TERM:'xterm-256color', AGORA_HOME:home, AGORA_URL:url,
  PI_CODING_AGENT_DIR:join(home,'profile'), PI_OFFLINE:'1'};
const options = {cwd:home, env};
const cli = (...args) => execFileSync(binary, args, {...options, encoding:'utf8'});
const probe = join(home, 'input.ts');

async function terminal(command, thread, name) {
  const args = [...command, '--offline', '--no-approve', '--no-session', '--no-context-files', '-e', probe];
  let output = '';
  const ready = Promise.withResolvers();
  let answered = false, delivered = false, confirmed = false;
  const child = Bun.spawn(args, {...options, terminal:{
    cols:140, rows:36,
    data(tty, data) {
      output = stripVTControlCharacters(output + Buffer.from(data).toString());
      delivered ||= output.includes('Delivery received');
      confirmed ||= output.includes('Queue and choice confirmed');
      if (/\d+ pending/.test(output)) ready.resolve();
      if (!answered && output.includes('Select a release')) {
        answered = true;
        tty.write('\r');
      }
      output = output.slice(-4096);
    },
  }});
  const done = child.exited;
  const timeout = AbortSignal.timeout(15000);
  const expired = once(timeout,'abort').then(() => { throw new Error('Pi timed out'); });
  try {
    await Promise.race([ready.promise, expired, done.then(() => {throw new Error('Pi exited before connecting');})]);
    const {agents} = await call(owner,'snapshot',{thread});
    const live = agents.filter(a => a.online && !a.local);
    assert.equal(live.length,1);
    const [agent] = live;
    assert.match(agent.name,name);
    assert.equal(agent.harness,'pi+steer');
    assert(agent.steering);
    await call(owner,'send',{thread, kind:'steer', to:agent.id, session:agent.steering, body:'check terminal delivery'});
    const code = await Promise.race([done, expired]);
    assert.equal(code,0);
    assert(delivered, 'The steering instruction did not reach Pi');
    if (command.includes('--no-extensions')) assert(confirmed, 'The queue lookup or terminal choice failed');
    const after = await call(owner,'snapshot',{thread});
    assert(!after.agents.find(a => a.id === agent.id).online);
  } catch (error) {
    console.error(output);
    throw error;
  } finally {
    child.terminal.close();
    if (child.exitCode === null) child.kill();
    await done;
  }
}

try {
  await writeFile(probe, `import install from './profile/extensions/agora.ts';
  import {validateToolArguments} from '@earendil-works/pi-ai';
  export default function probe(pi) {
    const registered = new Map();
    if (process.argv.includes('--no-extensions')) install({
      ...pi,
      registerTool(tool) {
        registered.set(tool.name, tool);
        pi.registerTool(tool);
      },
    });
    pi.on('input', async (event,ctx) => {
      const tools = pi.getActiveTools();
      if (event.source === 'extension' && event.text === 'check terminal delivery' &&
          ['agora_peers','agora_inbox','agora_ask','agora_finish'].every(name => tools.includes(name))) {
        process.stdout.write('Delivery received\\n');
        if (registered.size) {
          const run = async (name, args) => {
            const tool = registered.get(name);
            const id = crypto.randomUUID();
            const params = validateToolArguments(tool, {id, name, type:'toolCall', arguments:args});
            return tool.execute(id,params,undefined,undefined,ctx);
          };
          const queue = await run('agora_queue',{state:'ready'});
          const {requests} = JSON.parse(queue.content[0].text);
          const answer = await run('agora_ask',{question:'Select a release', choices:['Preview','Stable']});
          if (requests.some(r => r.topic === 'review.pi') && answer.details.answers[0].answer === 'Preview') {
            process.stdout.write('Queue and choice confirmed\\n');
          }
        }
      }
      ctx.shutdown();
      return {action:'handled'};
    });
  }`);
  const thread = JSON.parse(cli('create-thread','Pi test')).id;
  cli('--thread',thread,'pi-install');
  await terminal(['pi'],thread,/^pi-/);
  await terminal([binary,'--thread',thread,'pi','reviewer','--assist','--'],thread,/^reviewer$/);
  await call(owner,'send',{thread, kind:'request', topic:'review.pi', body:'Choose a release'});
  await terminal(['pi','--no-extensions'],thread,/^pi-/);
  console.log('passed: native Pi installation, named launch, steering, queue, interactive question and disconnect');
} finally { await workspace.close(); }
