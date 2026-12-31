import assert from 'node:assert/strict';
import { createHash, randomBytes, createECDH, hkdfSync, createDecipheriv } from 'node:crypto';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { pathToFileURL } from 'node:url';
import { relay } from '../remote/server.mjs';

const [, , url, home] = process.argv;
const owner = (await readFile(`${home}/owner.token`, 'utf8')).trim();
const server = relay(pathToFileURL(`${home}/space/`));
server.listen(0, '127.0.0.1');
await once(server, 'listening');
console.log(server.address().port);
const space = `http://127.0.0.1:${server.address().port}`;
const post = (path, data, token) => fetch(path, { method: 'POST', signal: AbortSignal.timeout(8000),
  headers: { 'Content-Type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) }, body: JSON.stringify(data) });
async function request(path, data, token, status = 200) {
  const response = await post(`${url}/${path}`, data, token);
  assert.equal(response.status, status, path);
  return response.json();
}
const control = (action, data = {}, status) => request(`remote/${action}`, data, owner, status);
const call = (op, data, token = owner, status) => request(`api/${op}`, { nonce: crypto.randomUUID(), ...data }, token, status);
async function session(title, name, harness = 'omp+steer') {
  const { id: thread } = await call('create_thread', { title });
  const { token } = await call('enroll', { thread, name, topics: [] });
  const launch = crypto.randomUUID();
  const connect = async (session = launch, client = harness) => {
    const { connection, history, steering } = await call('register', { thread, session, harness: client }, token);
    assert.equal(steering, true);
    assert.equal(history, true);
    const invoke = (op, data, status) => call(op, { thread, connection, ...data }, token, status);
    let seq = 0;
    return { thread, connection, token, invoke, connect, activity: (state, data = {}) => invoke('remote_activity', { state, seq: ++seq, ...data }) };
  };
  return connect();
}

async function client(raw) {
  const id = createHash('sha256').update(raw).digest('hex').slice(0, 32);
  const key = await crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt', 'decrypt']);
  return async (data, status = 200) => {
    const iv = randomBytes(12);
    const cipher = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: Buffer.from(`agora:1:request:${id}`) }, key, Buffer.from(JSON.stringify(data)));
    const frame = {id, iv: iv.toString('base64url'), data: Buffer.from(cipher).toString('base64url')};
    const response = await post(`${space}/v1/exchange`, frame);
    assert.equal(response.status, status);
    if (status !== 200) return;
    const sealed = await response.json();
    assert.deepEqual(Object.keys(sealed).sort(), ['data','iv']);
    const plain = await crypto.subtle.decrypt({ name:'AES-GCM', iv: Buffer.from(sealed.iv, 'base64url'),
      additionalData: Buffer.from(`agora:1:response:${id}:${frame.iv}`) }, key, Buffer.from(sealed.data, 'base64url'));
    return JSON.parse(Buffer.from(plain));
  };
}

async function pair(agent, steer, history, hours) {
  const {code} = await control('invite');
  const invite = await client(Buffer.from(code, 'base64url'));
  const key = randomBytes(32);
  const pair = { op: 'pair', key: key.toString('base64url'), name: 'Phone' };
  const {check} = await invite(pair);
  await invite(pair, 403);
  const phone = await client(key);
  assert.deepEqual(await phone({op:'view'}), {pending:true,check});
  const device = (await control('status')).devices.find(d => d.pending);
  assert.equal(device.check, check);
  const grant = {id:device.id, hours, grants:[{session:agent.connection,steer,history}]};
  if (hours === 1) {
    for (const invalid of [0,-1,1.5,721,'24',null]) {
      await control('approve',{...grant,hours:invalid},400);
    }
    await request('remote/approve',grant,agent.token,403);
    await control('approve',{...grant,persistent:true},400);
    await control('approve',{...grant,hours:undefined,persistent:'yes'},400);
    await control('replace',{...grant,hours:undefined},409);
  }
  if (!history) {
    await control('approve', {id: device.id, grants:[{session:agent.connection,steer,history:true}]}, 409);
  }
  const start = Date.now();
  await control('approve', grant);
  const {expires} = await phone({op:'view'});
  const approvedAt = expires - (hours ?? 24) * 3600000;
  assert(approvedAt >= start && approvedAt <= Date.now());
  await control('approve', grant, 409);
  return {phone,id:device.id};
}

const entry = (id,role,text) => ({id, role, text, at:Date.now(), clipped:false});
const metrics = {startedAt: Date.now()-120000, cost:1.25, context:1024, window:4096, tokens:7500};
const question = {
  id:crypto.randomUUID(), intro:'Choose a release',
  fields:[
    {type:'radio',name:'channel',label:'Channel',required:true,options:[{label:'Stable',value:'stable',selected:true},{label:'Preview',value:'preview'}]},
    {type:'checkbox',name:'platform',label:'Platforms',options:[{label:'Linux',value:'linux'},{label:'Mac',value:'mac'}]},
    {type:'textarea',name:'notes',label:'Note'},
  ],
};

const initialModel = {model:'local/alpha', serial:0};
async function actionFlow(agent, other) {
  const session = agent.connection;
  await agent.activity('idle',{history:true,actions:initialModel});
  const read = await pair(agent,false,true);
  const write = await pair(agent,true,true);
  const action = {op:'action',session,kind:'compact',expected:initialModel.model};
  assert.equal((await read.phone({op:'view'})).sessions[0].actions,undefined);
  assert.equal((await read.phone({...action,kind:'models',offset:0})).result,'busy');
  const {ticket} = (await write.phone({op:'view'})).sessions[0];
  for (const extra of [{kind:'unknown'},{expected:'local/stale'},{session:other.connection},{ticket:'expired'}]) {
    assert.equal((await write.phone({...action,ticket,...extra})).result,'busy');
  }
  await agent.activity('working',{history:true,actions:initialModel});
  assert.equal((await write.phone({...action,ticket})).result,'busy');
  await agent.activity('finished',{history:true,actions:initialModel});
  const pending = write.phone({...action,ticket});
  const {request} = await agent.invoke('remote_history',{wait:true});
  assert.deepEqual(request.action,{kind:'compact',expected:initialModel.model});
  await other.invoke('remote_history',{id:request.id,action:{result:'started'}},409);
  await agent.invoke('remote_history',{id:request.id,action:{result:'started',secret:'private'}});
  assert.deepEqual(await pending,{result:'started'});
  assert.equal((await write.phone({...action,ticket})).result,'busy');
  await control('history',{id:write.id,session,history:false});
  assert.equal((await write.phone({...action,kind:'models',offset:0})).result,'busy');
  await control('revoke',{id:write.id});
  await control('revoke',{id:read.id});
}

async function questionsFlow(agent, other) {
  const session = agent.connection;
  await agent.activity('waiting',{history:true,metrics});
  await agent.invoke('remote_activity',{state:'waiting',seq:2,history:true,metrics:{...metrics,private:'forbidden'}},400);
  await agent.invoke('remote_activity',{state:'working',seq:3,phase:'secret-tool'},400);
  await agent.invoke('remote_activity',{state:'finished',seq:3,phase:'reading'},400);
  const readOnly = await pair(agent,false,true);
  const writable = await pair(agent,true,true);
  const view = {op:'view',conversation:{session}};
  const data = {channel:'preview',platform:['linux','mac'],notes:'Test first'};
  const answer = {op:'answer',session,id:question.id,data};
  const get = async (browser,allowed) => {
    const pending = browser.phone(view);
    const {request} = await agent.invoke('remote_history',{wait:true});
    assert.equal(!!request.questions, allowed);
    const response = {id:request.id,page:{revision:'questions',messages:[],more:false},question};
    await agent.invoke('remote_history',{...response,question:{...question,html:'not a field'}},400);
    await agent.invoke('remote_history',response);
    const result = await pending;
    assert.deepEqual(result.sessions[0].metrics,metrics);
    assert.deepEqual(result.conversation.question,allowed ? question : undefined);
    return result;
  };
  await get(readOnly,false);
  assert((await readOnly.phone(answer)).error);
  assert((await writable.phone(answer)).error);
  const first = await get(writable,true);
  assert((await writable.phone({...answer,id:'expired'})).error);
  assert((await writable.phone({...answer,session:other.connection})).error);
  assert((await writable.phone({...answer,data:{nested:{}}})).error);
  assert((await writable.phone({...answer,data:{notes:'a'.repeat(12289)}})).error);
  const pending = writable.phone(answer);
  const {request} = await agent.invoke('remote_history',{wait:true});
  assert.deepEqual(request.answer,{id:question.id,data});
  await other.invoke('remote_history',{id:request.id,answered:true},409);
  await agent.invoke('remote_history',{id:request.id,answered:true});
  assert.deepEqual(await pending,{ok:true});
  assert((await writable.phone(answer)).error);
  await agent.activity('waiting',{history:true,metrics:{...metrics,cost:1.31}});
  const updated = await writable.phone({op:'view',since:first.revision});
  assert.equal(updated.sessions[0].metrics.cost,1.31);
  assert(!JSON.stringify(await control('status')).includes(question.intro));
  await agent.activity('waiting',{history:true,metrics});
  await get(writable,true);
  await agent.activity('finished',{history:true,metrics});
  assert((await writable.phone(answer)).error);
  await control('revoke',{id:writable.id});
  await control('revoke',{id:readOnly.id});
}

async function historyFlow(agent, other, basic) {
  await agent.activity('idle', {history:true});
  const {phone,id} = await pair(agent,false,true);
  const session = agent.connection;
  const query = {op:'view',conversation:{session}};
  const permission = {id,session,history:false};
  await request('remote/history',permission,agent.token,403);
  await control('history',{...permission,session:other.connection},409);
  await control('history',{id,session},400);
  assert((await basic({op:'history',session,history:true})).error);
  const prior = entry('p','user','Earlier prompt');
  const page = {revision:'r1',messages:[prior],more:false};
  const read = () => agent.invoke('remote_history',{wait:true});
  const submit = (id, page, status) => agent.invoke('remote_history',{id,page},status);
  assert.equal((await basic(query)).conversation,undefined);
  assert.equal((await phone({op:'view',conversation:{session:other.connection}})).conversation,undefined);
  await other.invoke('remote_history',{connection:session,wait:true},409);
  await submit('missing', page,409);
  const first = phone(query);
  const {request: initial} = await read();
  await other.invoke('remote_history',{id:initial.id,page},409);
  await submit(initial.id, {...page,private:'forbidden'},400);
  await submit(initial.id, {...page,messages:[{...prior,role:'toolResult'}]},400);
  await submit(initial.id, {...page,messages:[{...prior,metadata:'forbidden'}]},400);
  await submit(initial.id, page);
  const view = await first;
  assert.deepEqual(view.conversation,{session,...page});
  assert.equal(view.sessions[0].steer,false);
  assert.equal(view.sessions[0].history,true);
  assert(!JSON.stringify(await basic(query)).includes(prior.text));
  assert(!JSON.stringify(await control('status')).includes(prior.text));
  await submit(initial.id, page,409);
  const link = view.sessions[0].link;
  assert.equal((await basic({op:'view',link})).conversation,undefined);
  assert.equal((await phone({op:'view',link:crypto.randomUUID()})).conversation,undefined);
  const bookmarked = phone({op:'view',link});
  const opening = (await read()).request;
  const history = Array.from({length:24},(_,i) => entry(String(i),'user',`Prompt ${i}`));
  await agent.invoke('remote_history',{id:opening.id,page:{revision:'all',messages:history,more:false},task:'Stale task'});
  const loaded = await bookmarked;
  assert.equal(loaded.sessions[0].session,session);
  assert.deepEqual(loaded.conversation,{session,revision:'all',messages:history.slice(-6),more:true});
  const refresh = phone({...query,since:view.revision,conversation:{session,since:'r1'}});
  const tail = (await read()).request;
  assert.equal(tail.since,'r1');
  await submit(tail.id,{unchanged:true});
  assert.deepEqual(await refresh,{unchanged:true,conversation:{session,unchanged:true}});
  const earlier = phone({op:'view',conversation:{session,before:'p'}});
  const old = (await read()).request;
  assert.equal(old.before,'p');
  await submit(old.id,{reset:true});
  assert.deepEqual((await earlier).conversation,{session,before:'p',reset:true});
  const inFlight = phone(query);
  const stopped = (await read()).request;
  await control('history',permission);
  const limited = await inFlight;
  assert.equal(limited.sessions[0].history,false);
  assert.equal(limited.conversation,undefined);
  await submit(stopped.id,page,409);
  await control('history',{...permission,history:true});
  await submit(stopped.id,page,409);
  const pending = phone(query,403);
  const revoked = (await read()).request;
  await control('revoke',{id});
  await submit(revoked.id,page,409);
  await pending;
}

async function serviceCommand(command) {
  console.log(command);
  process.stdin.resume();
  const [reply] = await once(process.stdin,'data');
  process.stdin.pause();
  return reply.toString();
}

async function restart() {
  assert.equal(await serviceCommand('restart'),'ready\n');
}

function receiver(applicationServerKey) {
  const keys = createECDH('prime256v1');
  const auth = randomBytes(16);
  const subscription = {
    endpoint:`https://web.push.apple.com/${randomBytes(32).toString('base64url')}`,
    applicationServerKey, keys:{auth:auth.toString('base64url'),p256dh:keys.generateKeys().toString('base64url')},
  };
  let firstToken;
  const senders = new Set();
  async function expectPush(event, link, status = 201) {
    const packet = JSON.parse(await serviceCommand(`push ${status}`));
    assert.equal(packet.endpoint,subscription.endpoint);
    assert(+packet.ttl > 0 && +packet.ttl <= 120);
    assert.equal(packet.encoding,'aes128gcm');
    const [,token,key] = /^vapid t=([\w.-]+), k=([\w-]+)$/.exec(packet.auth);
    assert.equal(key,applicationServerKey);
    firstToken ??= token;
    assert.equal(token,firstToken,'Keep the same push authorization across events and restarts');
    assert(!(await readFile(`${home}/remote.json`,'utf8')).includes(token));
    const [header,claims,sig] = token.split('.');
    const publicKey = await crypto.subtle.importKey('raw',Buffer.from(key,'base64url'),{name:'ECDSA',namedCurve:'P-256'},false,['verify']);
    assert(await crypto.subtle.verify({name:'ECDSA',hash:'SHA-256'},publicKey,Buffer.from(sig,'base64url'),Buffer.from(`${header}.${claims}`)));
    const {aud,exp} = JSON.parse(Buffer.from(claims,'base64url'));
    assert.equal(aud,new URL(packet.endpoint).origin);
    assert(exp > Date.now()/1000 && exp < Date.now()/1000+86400);
    const body = Buffer.from(packet.data,'base64url');
    assert.equal(body.readUInt32BE(16),4096);
    assert.equal(body[20],65);
    const sender = body.subarray(21,86);
    assert(!senders.has(sender.toString('hex')), 'Every alert needs a fresh encryption key');
    senders.add(sender.toString('hex'));
    const info = Buffer.concat([Buffer.from('WebPush: info\0'),keys.getPublicKey(),sender]);
    const secret = hkdfSync('sha256',keys.computeSecret(sender),auth,info,32);
    const derive = (label,n) => hkdfSync('sha256',secret,body.subarray(0,16),`Content-Encoding: ${label}\0`,n);
    const cipher = createDecipheriv('aes-128-gcm',derive('aes128gcm',16),derive('nonce',12));
    cipher.setAuthTag(body.subarray(-16));
    const text = Buffer.concat([cipher.update(body.subarray(86,-16)),cipher.final()]).toString().replace(/\0+$/,'');
    assert(text.endsWith('\x02'));
    assert.deepEqual(JSON.parse(text.slice(0,-1)),{event,url:`https://huggingface.co/spaces/trial/remote${link ? `#session=${link}` : ''}`});
  }
  return {subscription,expectPush};
}

async function notificationFlow() {
  const agent = await session('Only shared thread','Sensitive name');
  const other = await session('Other','Unshared');
  await agent.activity('working');
  const {phone,id} = await pair(agent,false);
  const {alerts,sessions:[{link}]} = await phone({op:'view'});
  assert.equal(alerts.enabled,false);
  const push = (action,settings,subscription) => phone({op:'push',action,token:settings.token,subscription});
  const setup = (await push('setup',alerts)).alerts;
  const {subscription,expectPush} = receiver(setup.key);
  for (const endpoint of ['http://web.push.apple.com/a','https://web.push.apple.com.example.org/test','https://127.0.0.1/test','https://web.push.apple.com@localhost/test','https://web.push.apple.com:8080/a']) {
    assert((await push('enable',setup,{...subscription,endpoint})).error);
  }
  assert((await push('enable',setup,{...subscription,applicationServerKey:'different'})).error);
  const enabled = (await push('enable',setup,subscription)).alerts;
  assert(enabled.enabled);
  assert((await push('enable',setup,subscription)).error);
  assert(!(await readFile(`${home}/remote.json`,'utf8')).includes(subscription.endpoint));
  assert(!JSON.stringify(await control('status')).includes(subscription.keys.auth));
  await other.activity('working');
  await other.activity('finished');
  await agent.activity('waiting',{phase:'question'});
  await agent.activity('waiting',{phase:'question',metrics});
  await expectPush('input',link);
  await agent.activity('working');
  await agent.activity('finished');
  await agent.activity('finished',{metrics});
  await expectPush('finished',link);
  await push('test',enabled);
  await expectPush('test');
  await restart();
  const resumed = await agent.connect();
  await resumed.activity('finished');
  const saved = (await phone({op:'view'})).alerts;
  assert(saved.enabled);
  const test = (await push('test',saved)).alerts;
  assert((await push('test',saved)).error);
  await expectPush('test');
  await resumed.activity('working');
  await resumed.activity('waiting',{phase:'approval'});
  await expectPush('input',link,410);
  const gone = (await phone({op:'view'})).alerts;
  assert(!gone.enabled && gone.issue);
  assert((await push('test',test)).error);
  const fresh = (await push('setup',gone)).alerts;
  const replacement = receiver(fresh.key);
  const active = (await push('enable',fresh,replacement.subscription)).alerts;
  await resumed.activity('finished');
  await control('revoke',{id});
  await phone({op:'view'},403);
  const second = await pair(resumed,false);
  const again = (await second.phone({op:'view'})).alerts;
  assert(!again.enabled && again.token !== active.token);
  const next = (await second.phone({op:'push',action:'setup',token:again.token})).alerts;
  const final = receiver(next.key);
  const result = await second.phone({op:'push',action:'enable',token:next.token,subscription:final.subscription});
  await second.phone({op:'push',action:'test',token:result.alerts.token});
  await final.expectPush('test');
  await control('revoke',{id:second.id});
}

async function restartFlow() {
  const agent = await session('Persistent project','Editor','pi+steer');
  await agent.activity('idle',{history:true});
  const kept = await pair(agent,true,true,168);
  const limited = await pair(agent,false,true);
  await control('history',{id:limited.id,session:agent.connection,history:false});
  const revoked = await pair(agent,true,true);
  await control('revoke',{id:revoked.id});
  const before = await kept.phone({op:'view'});
  const [first] = before.sessions;
  const rename = {op:'rename',name:'Release editor',session:agent.connection,nonce:crypto.randomUUID()};
  assert((await limited.phone({...rename,ticket:first.ticket})).error);
  assert.equal((await kept.phone({...rename,ticket:first.ticket})).name,rename.name);
  assert((await kept.phone({...rename,ticket:first.ticket,name:'Reused ticket'})).error);
  const named = await kept.phone({op:'view',since:before.revision});
  assert.equal(named.sessions[0].name,rename.name);
  assert.equal(named.sessions[0].link,first.link);
  assert.equal((await limited.phone({op:'view'})).sessions[0].name,rename.name);
  await call('rename_session',{thread:agent.thread,session:agent.connection,name:'Desktop editor'});
  const renamed = await kept.phone({op:'view',since:named.revision});
  assert.equal(renamed.sessions[0].name,'Desktop editor');
  assert.equal((await control('status')).devices.find(d=>d.id===kept.id).grants[0].name,'Desktop editor');
  const {code} = await control('invite');
  const pending = await client(Buffer.from(code,'base64url'));
  const file = await readFile(`${home}/remote.json`,'utf8');
  for (const secret of [agent.connection,agent.thread,kept.id,first.link,code,'Persistent project','Phone']) {
    assert(!file.includes(secret));
  }
  await restart();
  await pending({op:'pair',name:'Late',key:randomBytes(32).toString('base64url')},403);
  await revoked.phone({op:'view'},403);
  const disconnected = await kept.phone({op:'view'});
  assert.equal(disconnected.expires,before.expires);
  assert.equal(disconnected.sessions[0].link,first.link);
  assert.equal(disconnected.sessions[0].state,'disconnected');
  assert.equal(disconnected.sessions[0].ticket,null);
  const resumed = await agent.connect();
  await resumed.activity('idle',{history:true});
  const restored = await kept.phone({op:'view',since:disconnected.revision});
  const [current] = restored.sessions;
  assert.equal(current.link,first.link);
  assert.equal(current.name,'Desktop editor');
  assert.equal(current.session,resumed.connection);
  assert.notEqual(current.session,first.session);
  assert.equal(current.history,true);
  assert.notEqual(current.ticket,first.ticket);
  const query = {op:'view',conversation:{session:current.session}};
  const read = kept.phone(query);
  const {request:historyRequest} = await resumed.invoke('remote_history',{wait:true});
  const page = {messages:[entry('a','assistant','Back online')],revision:'a',more:false};
  await resumed.invoke('remote_history',{id:historyRequest.id,page});
  assert.equal((await read).conversation.messages[0].text,'Back online');
  const readonly = await limited.phone(query);
  assert.equal(readonly.sessions[0].history,false);
  assert.equal(readonly.sessions[0].ticket,null);
  assert.equal(readonly.conversation,undefined);
  const send = {op:'steer',session:current.session,nonce:crypto.randomUUID(),body:'Continue here'};
  assert((await kept.phone({...send,ticket:first.ticket})).error);
  assert((await kept.phone({...send,ticket:current.ticket})).ok);
  assert.equal((await resumed.invoke('inbox',{kind:'steer'})).messages[0].body,send.body);
  await control('revoke',{id:limited.id});
  await restart();
  await limited.phone({op:'view'},403);
  // A different harness cannot inherit a grant even with the same actor and launch ID.
  const other = await agent.connect(undefined,'omp+steer');
  await other.activity('idle',{history:true});
  const isolated = await kept.phone({op:'view'});
  assert.equal(isolated.sessions[0].state,'disconnected');
  assert.equal(isolated.sessions[0].ticket,null);
  await other.invoke('disconnect',{});
  const replacement = await agent.connect(crypto.randomUUID());
  await replacement.activity('idle',{history:true});
  const stale = await kept.phone({op:'view',conversation:{session:replacement.connection}});
  assert.equal(stale.sessions[0].state,'disconnected');
  assert.equal(stale.sessions[0].ticket,null);
  assert.equal(stale.conversation,undefined);
  assert.deepEqual(stale.sessions[0].receipts,[]);
  const swap = {id:kept.id,grants:[{session:replacement.connection,steer:false,history:false}]};
  await request('remote/replace',swap,agent.token,403);
  await control('replace',{...swap,grants:[{...swap.grants[0],session:current.session}]},409);
  await control('replace',swap);
  const updated = await kept.phone({op:'view',since:stale.revision});
  assert.equal(updated.expires,before.expires);
  assert.equal(updated.sessions[0].session,replacement.connection);
  assert.equal(updated.sessions[0].name,'Editor');
  assert.equal(updated.sessions[0].ticket,null);
  assert.notEqual(updated.sessions[0].link,first.link);
  await control('replace',{...swap,persistent:true});
  const permanent = await kept.phone({op:'view',since:updated.revision});
  assert.equal(permanent.expires,null);
  assert.equal(permanent.sessions[0].link,updated.sessions[0].link);
  await restart();
  const rebooted = await kept.phone({op:'view'});
  assert.equal(rebooted.expires,null);
  assert.equal(rebooted.sessions[0].link,updated.sessions[0].link);
  const pin = {space:'trial/remote',sha:'a'.repeat(40)};
  await control('prepare-update',{...pin,sha:'b'.repeat(40)},409);
  const {update} = await control('prepare-update',pin);
  assert.equal((await control('status')).connected,false);
  await control('setup',{...pin,previous:pin.sha,update:'stale'},409);
  await control('setup',{...pin,previous:pin.sha,update,space:'trial/other'},409);
  await control('revoke',{id:kept.id});
  await restart();
  await kept.phone({op:'view'},403);
}

const markdown = [
  '## Release checks', '', '**Ready** for `v0.1`. <b>HTML stays text</b>', '',
  '- [x] Build the CLI', '- [ ] Check the [docs](https://example.org/docs)', '',
  '> Review the results before publishing.', '',
  '| Platform | Result |', '| --- | --- |', '| Linux | Passed |', '',
  '```sh', 'agora remote status', '```', '',
  '[Blocked](javascript:alert(1)) ![Diagram](https://example.org/image.png)',
  '', '<img src="target/ios-working.png" alt="Mobile conversation" width="300">',
].join('\n');

async function checkMarkdown(phone, container) {
  const body = phone.locator(`${container} .markdown`);
  await body.locator('h2').waitFor();
  assert.equal(await body.locator('strong').innerText(),'Ready');
  assert.equal(await body.locator('code').innerText(),'v0.1');
  assert.equal(await body.locator('pre').textContent(),'agora remote status\n');
  assert((await body.innerText()).includes('<b>HTML stays text</b>'));
  assert.equal(await body.locator('b,img,script,iframe').count(),0);
  assert.match(await body.innerText(),/Mobile conversation/);
  assert(!(await body.innerText()).includes('target/ios-working.png'));
  assert.equal(await body.locator('li input:checked:disabled').count(),1);
  assert.equal(await body.locator('table th').count(),2);
  assert.equal(await body.locator('table td').last().innerText(),'Passed');
  assert.equal(await body.locator('a').getAttribute('href'),'https://example.org/docs');
  assert.equal(await body.locator('a').getAttribute('rel'),'noopener noreferrer');
  assert(await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
}

async function persistentBrowser(engine, options) {
  const open = () => engine.launchPersistentContext(`${home}/browser-profile`,{
    ...options,viewport:{width:375,height:720},isMobile:true,hasTouch:true,
  });
  const agent = await session('Daily','Reader');
  await agent.activity('idle',{history:true});
  const {code} = await control('invite');
  let context = await open();
  try {
    let phone = await context.newPage();
    phone.setDefaultTimeout(10500);
    await phone.goto(`${space}/#pair=${code}`);
    await phone.locator('#name').fill('Personal phone');
    await phone.locator('#pair').click();
    await phone.locator('#check').waitFor();
    const [device] = (await control('status')).devices;
    assert.equal(device.check,await phone.locator('#check').innerText());
    await control('approve',{id:device.id,persistent:true,grants:[{session:agent.connection,steer:true,history:false}]});
    await phone.locator('.session').click();
    await phone.locator('#draft').waitFor();
    const link = phone.url();
    await context.close();
    await restart();
    const live = await agent.connect();
    await live.activity('idle',{history:true});
    context = await open();
    phone = await context.newPage();
    phone.setDefaultTimeout(10500);
    await phone.goto(link);
    await phone.locator('#draft').waitFor();
    await phone.locator('#settings').click();
    assert.equal(await phone.locator('#info-expiry').innerText(),'Paired until revoked');
    await phone.locator('#close-info').click();
    await live.invoke('disconnect',{});
    const awake = await agent.connect();
    await awake.activity('working',{history:true});
    await phone.locator('#state').filter({hasText:'Running'}).waitFor();
    await phone.locator('#draft').fill('After restart');
    await phone.locator('#send').click();
    await phone.locator('.receipt[data-status=\"open\"]').waitFor();
    assert.deepEqual((await awake.invoke('inbox',{kind:'steer'})).messages.map(m=>m.body),['After restart']);
    await control('revoke',{id:device.id});
    await restart();
    await phone.reload();
    await phone.getByText('Access ended').waitFor();
  } finally { await context.close(); }
}

async function browserFlow(engine, options, agent, withHistory = false) {
  const browser = await engine.launch(options);
  try {
    const other = !withHistory && await session('Research notes','Writer');
    if (other) await other.activity('idle',{history:true});
    const desktop = await browser.newPage();
    const phone = await browser.newPage({viewport:{width:375,height:720},isMobile:true,hasTouch:true});
    for (const page of [phone,desktop]) page.setDefaultTimeout(10500);
    if (withHistory) await phone.clock.install();
    const local = key => desktop.getByTestId(`remote-${key}`);
    await desktop.goto(`${url}/#token=${owner}`);
    await local('open').click();
    await local('invite').click();
    await local('qr').waitFor();
    const code = await local('code').inputValue();
    await phone.goto(`${space}/#pair=${code}`);
    await phone.locator('#name').fill('Test browser');
    assert.equal(phone.url(), `${space}/`);
    await phone.locator('#pair').click();
    await phone.locator('#check').waitFor();
    assert.equal(await phone.locator('#check').innerText(), await local('check').innerText());
    await local('confirm').check();
    const target = desktop.locator(`[data-session="${agent.connection}"]`);
    assert(await target.getByTestId('remote-steer').isDisabled());
    assert(await local('approve').isDisabled());
    await target.getByTestId(withHistory ? 'remote-history' : 'remote-view').check();
    assert(!await target.getByTestId('remote-steer').isChecked());
    await target.getByTestId('remote-steer').check();
    if (other) await desktop.locator(`[data-session="${other.connection}"]`).getByTestId('remote-view').check();
    assert.equal(await local('duration').inputValue(),'24');
    const hours = withHistory ? 720 : 168;
    await local('duration').selectOption(String(hours));
    const start = Date.now();
    await local('approve').click();
    const search = phone.getByRole('searchbox',{name:'Find a thread'});
    await search.waitFor();
    if (other) {
      await phone.locator('#notifications').click();
      await phone.locator('#get-setup-code').click();
      await phone.locator('#open-alerts').waitFor();
      await phone.locator('#setup-code').waitFor();
      await phone.locator('#copy-status').filter({hasText:/copied|copy the setup code/}).waitFor();
      assert.match(await phone.locator('#setup-code').inputValue(),/^[\w-]{87}$/);
      const push = receiver(await phone.locator('#setup-code').inputValue());
      await phone.locator('#return-code').fill(JSON.stringify(push.subscription));
      await phone.locator('#enable-alerts').click();
      await phone.locator('#test-notification').click();
      await phone.locator('#alerts-status').filter({hasText:'Test queued'}).waitFor();
      await push.expectPush('test');
      await phone.locator('#disable-alerts').click();
      await phone.locator('#get-setup-code').waitFor();
      await phone.locator('#close-alerts').click();
      assert.equal(await phone.locator('.session').count(),2);
      await search.fill('hidden');
      await phone.getByText('No matching threads').waitFor();
      assert.equal(await phone.locator('.session').count(),0);
      await search.press('Escape');
      assert.equal(await phone.locator('.session').count(),2);
      await search.fill('  ReSEarch ');
      assert.equal(await phone.locator('.session strong').innerText(),'Writer');
      await search.press('Enter');
      await phone.getByRole('heading',{name:'Writer'}).waitFor();
      await phone.keyboard.press('Control+k');
      await search.waitFor();
      await phone.waitForFunction(() => document.activeElement === document.querySelector('#thread-search'));
      assert.equal(await search.inputValue(),'');
      await phone.keyboard.press('Meta+k');
      await phone.keyboard.type('mobile');
      assert.equal(await phone.locator('.session strong').innerText(),'Agent');
    }
    await phone.locator('.session').click();
    const [device] = (await control('status')).devices;
    const approvedAt = device.expires - hours * 3600000;
    assert(approvedAt >= start && approvedAt <= Date.now());
    if (withHistory) {
      const first = entry('1','user','Why is the queue paused?');
      const repeated = entry('2','user',first.text);
      const answer = entry('3','assistant','All <b>clear</b>');
      const tail = {messages:[repeated,answer],revision:'3',more:true};
      const respond = async (page, before, form, task) => {
        const {request} = await agent.invoke('remote_history',{wait:true});
        assert.equal(request.before,before);
        if (form) assert(request.questions);
        await agent.invoke('remote_history',{id:request.id,page,question:form,task});
      };
      await respond(tail);
      const rows = phone.locator('#messages .message p');
      await phone.getByText(answer.text,{exact:true}).waitFor();
      await phone.locator('#earlier').click();
      await respond({messages:[first],revision:'1',more:false},'2');
      await phone.locator('.message[data-id=\"1\"]').waitFor();
      assert.deepEqual(await rows.allTextContents(),[first.text,repeated.text,answer.text]);
      const next = entry('4','user','Inspect the queue');
      await respond({messages:[answer,next],revision:'4',more:true});
      await phone.getByText(next.text,{exact:true}).waitFor();
      assert.deepEqual(await rows.allTextContents(),[first.text,repeated.text,answer.text,next.text]);
      assert(await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      const release = Promise.withResolvers();
      await phone.route('**/v1/exchange',async route => {
        await release.promise;
        await route.continue();
      },{times:1});
      await phone.locator('#draft').fill(next.text);
      await phone.locator('#send').click();
      await phone.locator('#outgoing [data-status="sending"]').waitFor();
      assert.equal(await phone.locator('#outgoing p').innerText(),next.text);
      assert.equal(await phone.locator('#draft').inputValue(),'');
      release.resolve();
      await phone.locator('#outgoing [data-status="open"]').waitFor();
      const {messages:[sent]} = await agent.invoke('inbox',{kind:'steer'});
      await agent.invoke('ack',{id:sent.id});
      await respond({unchanged:true});
      await phone.locator('#outgoing [data-status="acked"]').waitFor();
      const confirmed = entry('confirmed','user',next.text);
      await respond({messages:[next,confirmed],revision:'confirmed',more:true});
      await phone.locator('[data-id="confirmed"]').waitFor();
      assert.equal(await phone.locator('#outgoing .message').count(),0);
      assert.equal(await phone.getByText(next.text,{exact:true}).count(),2);
      let exchanges = 0;
      const countExchange = req => { if (req.url().endsWith('/v1/exchange')) exchanges++; };
      phone.on('request',countExchange);
      await phone.reload();
      await respond(tail);
      await phone.getByText(answer.text,{exact:true}).waitFor();
      phone.off('request',countExchange);
      assert.equal(exchanges,1,'A bookmark should load the conversation with the first view');
      assert.deepEqual(await rows.allTextContents(),[repeated.text,answer.text]);
      assert(await phone.locator('#timeline').evaluate(el=>el.clientHeight > innerHeight * .62));
      const actionReply = async (expected, result) => {
        const {request} = await agent.invoke('remote_history',{wait:true});
        assert.deepEqual(request.action,expected);
        await agent.invoke('remote_history',{id:request.id,action:result});
      };
      await phone.locator('#draft').fill('Keep my draft');
      await phone.locator('#composer').getByRole('button',{name:'Settings'}).click();
      await phone.getByRole('button',{name:'Rename',exact:true}).click();
      await phone.getByLabel('Session name').fill('Deployment review');
      await phone.getByRole('button',{name:'Save name'}).click();
      await phone.locator('#full-session').filter({hasText:'Deployment review'}).waitFor();
      await desktop.getByText('Mobile / Deployment review',{exact:true}).waitFor();
      assert.equal((await call('snapshot',{thread:agent.thread})).agents.find(a=>a.steering===agent.connection).session_name,'Deployment review');
      assert.equal(await phone.locator('#active-model').innerText(),initialModel.model);
      await phone.locator('#choose-model').click();
      const model = 'other/beta';
      const models = Array.from({length:128},(_,i)=>`local/model-${i}`);
      await actionReply({kind:'models',expected:initialModel.model,offset:0},{result:'models',models,more:true});
      await phone.locator('#model-filter').fill('BETA');
      await actionReply({kind:'models',expected:initialModel.model,offset:128},{result:'models',models:[model],more:false});
      await phone.locator('#models button').waitFor();
      assert.equal(await phone.locator('#models button').count(),1);
      await phone.locator('#models button').click();
      await phone.locator('#apply-action').click();
      await actionReply({kind:'switch',expected:initialModel.model,model},{result:'started'});
      await agent.activity('idle',{history:true,metrics,actions:{model,serial:1,status:'switched'}});
      await phone.locator('#active-model').filter({hasText:model}).waitFor();
      await phone.locator('#compact').click();
      await phone.locator('#cancel-action').click();
      await phone.locator('#compact').click();
      await phone.locator('#apply-action').click();
      await actionReply({kind:'compact',expected:model},{result:'started'});
      await agent.activity('idle',{history:true,metrics,actions:{model,serial:2,status:'compacting'}});
      await phone.locator('#state').filter({hasText:'Compacting'}).waitFor();
      assert(await phone.locator('#compact').isDisabled());
      await agent.activity('idle',{history:true,metrics,actions:{model,serial:2,status:'compacted'}});
      await phone.locator('#action-status').filter({hasText:'compacted'}).waitFor();
      await phone.locator('#close-info').click();
      assert.equal(await phone.locator('#draft').inputValue(),'Keep my draft');
      assert.equal((await agent.invoke('inbox',{kind:'steer'})).messages.length,0);
      await phone.locator('#draft').fill('Still typing');
      const statusVisible = () => phone.evaluate(() => {
        const status = document.querySelector('#progress').getBoundingClientRect();
        const draft = document.querySelector('#draft').getBoundingClientRect();
        return document.activeElement.id === 'draft' && status.top >= 0 && status.bottom <= draft.top &&
          draft.top - status.bottom < 32 && draft.bottom <= innerHeight;
      });
      await phone.setViewportSize({width:375,height:340});
      assert(await statusVisible());
      await agent.activity('working',{history:true,metrics,phase:'reading'});
      await phone.clock.fastForward(2100);
      const long = entry('long','assistant','## Release checks\n\nThe **preview** is ready. I found two differences between the builds:\n\n- The preview uses the new configuration.\n- The production branch still uses the previous settings.\n\n'+('Read the output before continuing.\n\n'.repeat(35)));
      await respond({messages:[answer,long],revision:'long',more:true});
      await phone.getByText('Reading files',{exact:true}).waitFor();
      assert(await statusVisible());
      assert.equal(await phone.locator('#draft').inputValue(),'Still typing');
      await phone.setViewportSize({width:375,height:720});
      await phone.locator('#draft').fill('');
      await phone.locator('#draft').blur();
      await phone.locator('#latest').waitFor();
      assert(await phone.locator('[data-id="long"]').evaluate(el=>Math.abs(el.getBoundingClientRect().top-document.querySelector('#timeline').getBoundingClientRect().top)<3));
      await agent.activity('working',{history:true,metrics,phase:'editing'});
      await phone.clock.fastForward(500);
      await respond({unchanged:true},undefined,undefined,'Updating the release checklist');
      await phone.getByText('Updating the release checklist',{exact:true}).waitFor();
      const motion = () => phone.locator('#state').evaluate(el=>getComputedStyle(el,'::before').animationName);
      assert.notEqual(await motion(),'none');
      await phone.emulateMedia({reducedMotion:'reduce'});
      assert.equal(await motion(),'none');
      await phone.emulateMedia({reducedMotion:'no-preference'});
      assert.match(await phone.locator('#duration').innerText(),/\d+s/);
      assert(await phone.locator('#latest').evaluate(el=>el.getBoundingClientRect().bottom<=document.querySelector('#timeline').getBoundingClientRect().top));
      await phone.locator('#latest').click();
      for (const [width,height] of [[320,568],[740,360],[375,720]]) {
        await phone.setViewportSize({width,height});
        assert(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      }
      await agent.activity('waiting',{history:true,metrics,phase:'approval'});
      await phone.clock.fastForward(2100);
      await respond({unchanged:true});
      await phone.getByText('Approve on computer',{exact:true}).waitFor();
      assert.equal(await motion(),'none');
      assert.equal(await phone.getByText('Updating the release checklist').count(),0);
      await agent.activity('waiting',{history:true,metrics,phase:'question'});
      await phone.clock.fastForward(2100);
      await respond({unchanged:true},undefined,question);
      await phone.locator('#question').waitFor();
      await phone.locator('#navigation').getByRole('button',{name:'Settings',exact:true}).click();
      assert.match(await phone.locator('#cost').innerText(),/1\.25/);
      assert.equal((await phone.locator('#context').innerText()).replaceAll(',',''),'1024 / 4096 tokens (25%)');
      await phone.locator('#close-info').click();
      await phone.locator('#question [name=channel][value=preview]').check();
      await phone.locator('#question [name=platform][value=linux]').check();
      await phone.locator('#question [name=platform][value=mac]').check();
      await phone.locator('#question [name=notes]').fill('Ready');
      await phone.getByRole('button',{name:'View chat'}).click();
      assert(await phone.locator('#timeline').isVisible());
      await phone.getByRole('button',{name:'Answer',exact:true}).click();
      assert.equal(await phone.locator('#question [name=notes]').inputValue(),'Ready');
      for (const [width,height] of [[375,720],[820,1180],[1024,768],[1600,920]]) {
        await phone.setViewportSize({width,height});
        const bounds = await phone.evaluate(() => {
          const chat = document.querySelector('#history').getBoundingClientRect();
          const controls = document.querySelector('#controls').getBoundingClientRect();
          return {fits:document.documentElement.scrollWidth <= innerWidth,apart:chat.right <= controls.left,width:chat.width};
        });
        assert(bounds.fits,`overflow at ${width}`);
        if (width>=1024) {
          assert(bounds.apart && bounds.width>400, `layout at ${width}`);
          const button = await phone.locator('#answer').boundingBox();
          assert(button.y >= 0 && button.y + button.height <= height, `submit outside viewport at ${width}`);
        }
      }
      await respond({unchanged:true},undefined,question);
      assert.equal(await phone.locator('#question [name=notes]').inputValue(),'Ready');
      await phone.locator('#answer').click();
      const reply = (await agent.invoke('remote_history',{wait:true})).request;
      assert.deepEqual(reply.answer,{id:question.id,data:{channel:'preview',platform:['linux','mac'],notes:'Ready'}});
      await agent.invoke('remote_history',{id:reply.id,answered:true});
      await agent.activity('working',{history:true,metrics});
      await respond({unchanged:true});
      await phone.locator('#question').waitFor({state:'hidden'});
      const rich = entry('5','assistant',markdown);
      await respond({messages:[answer,rich],revision:'rich',more:true});
      await checkMarkdown(phone,'#messages [data-id="5"]');
      const revised = entry('5','assistant','**Updated**');
      await respond({messages:[answer,revised],revision:'updated',more:true});
      await phone.locator('#messages [data-id="5"] .markdown strong').filter({hasText:'Updated'}).waitFor();
      await local('change-history').click();
      await phone.getByText('New answers only',{exact:true}).waitFor();
      assert.equal(await rows.count(),0);
      assert(await phone.locator('#draft').isVisible());
      await local('change-history').click();
      await respond({messages:[],revision:'5',more:false});
      await phone.getByText('No messages yet.',{exact:true}).waitFor();
      await phone.clock.fastForward(25 * 86400000);
      await respond({unchanged:true});
      assert(await phone.locator('#draft').isVisible());
      await phone.clock.fastForward(6 * 86400000);
      await phone.getByText('Access ended').waitFor();
      await local('revoke').click();
      return;
    }
    await local('edit').click();
    assert.equal(await local('duration').inputValue(),'keep');
    await local('duration').selectOption('persistent');
    await local('approve').click();
    await desktop.getByText('Until revoked',{exact:true}).waitFor();
    await phone.reload();
    await phone.locator('#settings').click();
    await phone.locator('#info-expiry').filter({hasText:'Paired until revoked'}).waitFor();
    assert(!await phone.locator('#rename').isVisible());
    await phone.locator('#close-info').click();
    await phone.locator('#draft').fill('Inspect the queue');
    await phone.locator('#send').click();
    await phone.locator('.receipt[data-status="open"]').waitFor();
    const {messages} = await agent.invoke('inbox', {kind:'steer'});
    assert.deepEqual(messages.map(m => m.body), ['Inspect the queue']);
    await agent.invoke('ack', {id:messages[0].id});
    const {turn} = await agent.activity('working', {turnStart:true});
    await agent.activity('finished', {turn, reply:markdown});
    await phone.locator('.receipt[data-status="acked"]').waitFor();
    await phone.reload();
    await checkMarkdown(phone,'.reply');
    assert.equal(await phone.locator('.reply').count(),1);
    assert(!((await phone.locator('body').innerText()).includes('Hidden')));
    assert(await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await phone.locator('#draft').fill('Unsaved');
    await phone.context().setOffline(true);
    await phone.getByText('Reconnecting…').waitFor();
    await phone.context().setOffline(false);
    await phone.locator('#draft').waitFor();
    assert.equal(await phone.locator('#draft').inputValue(),'Unsaved');
    await phone.route('**/v1/exchange', route => route.fulfill({status:403,body:'Sign in'}));
    await phone.reload();
    await phone.getByText('Sign-in required').waitFor();
    assert(!await phone.locator('#setup').isVisible());
    await phone.unroute('**/v1/exchange');
    await phone.route('**/v1/exchange', () => {});
    await phone.reload();
    await phone.getByText('Waiting for computer').waitFor();
    await phone.locator('#repair').click();
    await phone.locator('#code').waitFor();
    await phone.unroute('**/v1/exchange');
    await phone.locator('#resume').click();
    await checkMarkdown(phone,'.reply');
    await local('revoke').click();
    await phone.getByText('Access ended').waitFor();
    assert.equal(await phone.locator('.reply').count(),0);
    await phone.locator('#code').waitFor();
    await local('invite').click();
    const nextCode = await local('code').inputValue();
    await phone.goto(`${space}/#pair=${nextCode}`);
    await phone.locator('#resume').waitFor();
    assert.equal(await phone.locator('#code').inputValue(), nextCode);
    await phone.locator('#name').fill('Repaired phone');
    await phone.locator('#pair').click();
    await phone.locator('#check').waitFor();
    assert.equal(await phone.locator('#check').innerText(),await local('check').innerText());
    await local('confirm').check();
    await target.getByTestId('remote-view').check();
    await local('approve').click();
    await phone.locator('.session').waitFor();
    await phone.reload();
    await phone.locator('.session').click();
    await phone.getByText('New answers only',{exact:true}).click();
    await phone.getByText('Share conversation',{exact:true}).waitFor();
    assert(await phone.getByText('View only',{exact:true}).isVisible());
    assert(!await phone.locator('#draft').isVisible());
    await agent.activity('finished',{history:true});
    await local('change-history').click();
    const {request} = await agent.invoke('remote_history',{wait:true});
    const messagesBeforePairing = [entry('u','user','What did I ask earlier?'),entry('a','assistant','Here is the earlier answer.')];
    await agent.invoke('remote_history',{id:request.id,page:{messages:messagesBeforePairing,revision:'original',more:false}});
    await phone.getByText('Here is the earlier answer.',{exact:true}).waitFor();
    assert.deepEqual(await phone.locator('#messages .message p').allTextContents(),messagesBeforePairing.map(m=>m.text));
    assert(!await phone.locator('#draft').isVisible());
    await local('revoke').click();
    await phone.getByText('Access ended').waitFor();
  } finally { await browser.close(); }
}

try {
  const visible = await session('Visible','Reviewer');
  const hidden = await session('Hidden','Confidential');
  await request('remote/status',{},hidden.token,403);
  await request('remote/invite',{},hidden.token,403);
  await hidden.invoke('remote_activity',{connection:visible.connection,state:'idle',seq:50},409);
  await hidden.activity('idle');
  const initial = await visible.activity('working',{turnStart:true});
  assert.equal(initial.sharing,false);
  const {phone,id} = await pair(visible,false,undefined,1);
  const view = await phone({op:'view'});
  assert.equal(view.sessions.length,1);
  assert.equal(view.sessions[0].ticket,null);
  assert(!JSON.stringify(view).includes('Hidden'));
  const steer={op:'steer',body:'Change direction',session:visible.connection,nonce:crypto.randomUUID()};
  assert((await phone(steer)).error);
  await visible.activity('finished',{reply:'Previous turn'});
  assert.deepEqual((await phone({op:'view'})).sessions[0].replies,[]);
  const {turn} = await visible.activity('working',{turnStart:true});
  await control('revoke',{id});
  await phone({op:'view'},403);
  const second=await pair(visible,true);
  await visible.activity('finished',{turn,reply:'Reply for revoked device'});
  await historyFlow(visible,hidden,second.phone);
  const snapshot = await second.phone({op:'view'});
  assert.deepEqual(snapshot.sessions[0].replies,[]);
  assert.deepEqual(await second.phone({op:'view',since:snapshot.revision}),{unchanged:true});
  const ticket=snapshot.sessions[0].ticket;
  assert((await second.phone({...steer,ticket,session:hidden.connection})).error);
  assert((await second.phone({...steer,ticket})).ok);
  assert((await second.phone({...steer,ticket})).error);
  const renewed=(await second.phone({op:'view'})).sessions[0].ticket;
  await second.phone({...steer,ticket:renewed});
  assert.equal((await visible.invoke('inbox',{kind:'steer'})).messages.length,1);
  const stale=(await second.phone({op:'view'})).sessions[0].ticket;
  await visible.invoke('disconnect',{});
  await control('history',{id:second.id,session:visible.connection,history:true},409);
  await call('register',{thread:visible.thread,session:'Replacement',harness:'omp+steer'},visible.token);
  assert((await second.phone({...steer,nonce:crypto.randomUUID(),ticket:stale})).error);
  const gone=(await second.phone({op:'view'})).sessions[0];
  assert.equal(gone.state,'disconnected');
  assert.equal(gone.receipts[0].status,'expired');
  await control('revoke',{id:second.id});
  const interactive = await session('Questions','Planner','pi+steer');
  await questionsFlow(interactive,hidden);
  await actionFlow(interactive,hidden);
  if (process.env.AGORA_TEST_CHROME || process.env.AGORA_TEST_WEBKIT) {
    const {chromium, webkit} = await import('playwright-core');
    const engine = process.env.AGORA_TEST_WEBKIT ? webkit : chromium;
    const options = engine === chromium ? {executablePath:process.env.AGORA_TEST_CHROME} : {};
    const browserAgent = await session('Mobile','Agent');
    await browserAgent.activity('idle',{history:true});
    await browserFlow(engine, options, browserAgent);
    await browserAgent.invoke('heartbeat',{});
    await browserAgent.activity('idle',{history:true,metrics,actions:initialModel});
    await browserFlow(engine, options, browserAgent,true);
    await persistentBrowser(engine, options);
  }
  await restartFlow();
  await notificationFlow();
  await control('disable');
  assert.equal((await control('status')).enabled,false);
} finally {
  server.close();
  server.closeAllConnections();
}
