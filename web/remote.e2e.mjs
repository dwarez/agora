import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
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
async function session(title, name) {
  const { id: thread } = await call('create_thread', { title });
  const { token } = await call('enroll', { thread, name, topics: [] });
  const { connection, history } = await call('register', { thread, session: crypto.randomUUID(), harness: 'omp+steer' }, token);
  assert.equal(history, true);
  const invoke = (op, data, status) => call(op, { thread, connection, ...data }, token, status);
  let seq = 0;
  return { thread, connection, token, invoke, activity: (state, data = {}) => invoke('remote_activity', { state, seq: ++seq, ...data }) };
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

async function pair(agent, steer, history) {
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
  const grant = {id:device.id, grants:[{session:agent.connection,steer,history}]};
  if (!history) {
    await control('approve', {id: device.id, grants:[{session:agent.connection,steer,history:true}]}, 409);
  }
  await control('approve', grant);
  await control('approve', grant, 409);
  return {phone,id:device.id};
}

const entry = (id,role,text) => ({id, role, text, at:Date.now(), clipped:false});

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

async function browserFlow(agent, withHistory = false) {
  const {chromium} = await import('playwright-core');
  const browser = await chromium.launch({executablePath:process.env.AGORA_TEST_CHROME});
  try {
    const desktop = await browser.newPage();
    const phone = await browser.newPage({viewport:{width:375,height:720},isMobile:true,hasTouch:true});
    for (const page of [phone,desktop]) page.setDefaultTimeout(10500);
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
    await local('approve').click();
    await phone.locator('.session').click();
    if (withHistory) {
      const first = entry('1','user','Why is the queue paused?');
      const repeated = entry('2','user',first.text);
      const answer = entry('3','assistant','All <b>clear</b>');
      const tail = {messages:[repeated,answer],revision:'3',more:true};
      const respond = async (page, before) => {
        const {request} = await agent.invoke('remote_history',{wait:true});
        assert.equal(request.before,before);
        await agent.invoke('remote_history',{id:request.id,page});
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
      await phone.reload();
      await respond(tail);
      await phone.getByText(answer.text,{exact:true}).waitFor();
      assert.deepEqual(await rows.allTextContents(),[repeated.text,answer.text]);
      await local('change-history').click();
      await phone.getByText('New answers only',{exact:true}).waitFor();
      assert.equal(await rows.count(),0);
      assert(await phone.locator('#draft').isVisible());
      await local('change-history').click();
      await respond({messages:[],revision:'5',more:false});
      await phone.getByText('No messages yet.',{exact:true}).waitFor();
      await local('revoke').click();
      await phone.getByText('Access ended').waitFor();
      return;
    }
    await phone.locator('#draft').fill('Inspect the queue');
    await phone.locator('#send').click();
    await phone.locator('.receipt[data-status="open"]').waitFor();
    const {messages} = await agent.invoke('inbox', {kind:'steer'});
    assert.deepEqual(messages.map(m => m.body), ['Inspect the queue']);
    await agent.invoke('ack', {id:messages[0].id});
    const {turn} = await agent.activity('working', {turnStart:true});
    await agent.activity('finished', {turn, reply:'All <b>clear</b>'});
    await phone.locator('.receipt[data-status="acked"]').waitFor();
    await phone.reload();
    await phone.getByText('All <b>clear</b>', {exact:true}).waitFor();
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
    await phone.getByText('All <b>clear</b>', {exact:true}).waitFor();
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
    await phone.getByText('New answers only',{exact:true}).waitFor();
    await phone.getByText('Share conversation',{exact:true}).waitFor();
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
  const {phone,id} = await pair(visible,false);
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
  if (process.env.AGORA_TEST_CHROME) {
    const browserAgent = await session('Mobile','Agent');
    await browserAgent.activity('idle',{history:true});
    await browserFlow(browserAgent);
    await browserAgent.activity('idle',{history:true});
    await browserFlow(browserAgent,true);
  }
  await control('disable');
  assert.equal((await control('status')).enabled,false);
} finally {
  server.close();
  server.closeAllConnections();
}
