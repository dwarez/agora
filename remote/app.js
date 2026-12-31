const $ = id => document.getElementById(id);
const signed = new URLSearchParams(location.search).get('__sign');
const headers = {'Content-Type':'application/json'};
if (signed) headers.Authorization = `Bearer ${signed}`;
function syncLink() {
  if (window.parent !== window) window.parent.postMessage({hash: location.hash.slice(1)}, 'https://huggingface.co');
}

function takeInvite() {
  const hash = new URLSearchParams(location.hash.slice(1));
  if (!hash.has('pair')) return false;
  history.replaceState(null, '', location.pathname + location.search);
  syncLink();
  $('code').value = hash.get('pair');
  return true;
}
let invited = takeInvite();

const utf8 = new TextEncoder();
const forbidden = new Error('Access denied');
const signIn = new Error('Sign in to Hugging Face');
const random = size => crypto.getRandomValues(new Uint8Array(size));
const encode = bytes => btoa(String.fromCharCode(...bytes)).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
function decode(text) {
  if (Uint8Array.fromBase64) return Uint8Array.fromBase64(text, {alphabet: 'base64url'});
  const raw = atob(text.replaceAll('-', '+').replaceAll('_', '/'));
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return bytes;
}

async function credential(raw) {
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', raw), 0, 16);
  const id = Array.from(digest, b => b.toString(16).padStart(2, '0')).join('');
  const key = await crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt', 'decrypt']);
  return {id, key};
}

async function exchange({id, key}, message, controller) {
  const nonce = random(12);
  const iv = encode(nonce);
  const ciphertext = await crypto.subtle.encrypt({
    name: 'AES-GCM', iv: nonce, additionalData: utf8.encode(`agora:1:request:${id}`),
  }, key, utf8.encode(JSON.stringify(message)));
  const timer = setTimeout(() => controller.abort(), 16000);
  try {
    const response = await fetch('/v1/exchange', {
      method: 'POST', headers, credentials: signed ? 'omit' : 'same-origin',
      body: JSON.stringify({id, iv, data: encode(new Uint8Array(ciphertext))}),
      cache: 'no-store', redirect: 'error', signal: controller.signal,
    });
    if (response.status === 401 || response.status === 403) {
      if (response.status === 403 && (await response.json().catch(() => null))?.denied === true) throw forbidden;
      throw signIn;
    }
    if (!response.ok) throw new Error('Disconnected');
    const frame = await response.json();
    if (!/^[\w-]{16}$/.test(frame.iv)) throw new Error('Invalid response');
    const plaintext = await crypto.subtle.decrypt({
      name: 'AES-GCM', iv: decode(frame.iv), additionalData: utf8.encode(`agora:1:response:${id}:${iv}`),
    }, key, decode(frame.data));
    return JSON.parse(new TextDecoder('utf-8', {fatal: true}).decode(plaintext));
  } finally {
    clearTimeout(timer);
  }
}

// Only the non-extractable device credential and its comparison code survive a reload.
function storage(operation) {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('agora-remote', 1);
    open.onupgradeneeded = () => open.result.createObjectStore('pairing');
    open.onerror = reject;
    open.onsuccess = () => {
      const db = open.result;
      try {
        const tx = db.transaction('pairing', 'readwrite');
        const request = operation(tx.objectStore('pairing'));
        tx.oncomplete = () => resolve(request.result);
        tx.onabort = reject;
      } catch (error) {
        reject(error);
      } finally {
        db.close();
      }
    };
  });
}

let device, stopped = false;
let view, current, chat, fullAt, pollTimer, expiryTimer, connectTimer, request, sending;
let question, answering;
let retryDelay = 2000;
const drafts = new Map();
let channel;
try {
  channel = new BroadcastChannel('agora-remote');
} catch {
  // Some private browsing contexts disable cross-tab messaging.
}
const states = {
  idle: 'Idle', working: 'Running', waiting: 'Waiting',
  finished: 'Finished', disconnected: 'Disconnected', connected: 'Connected',
};
const statuses = {
  sending: 'Sending…', open: 'Accepted locally', acked: 'Picked up by agent',
  expired: 'Expired', uncertain: 'Delivery uncertain',
};
const time = new Intl.DateTimeFormat(undefined, {dateStyle: 'medium', timeStyle: 'short'});
const usd = new Intl.NumberFormat('en-US', {style: 'currency', currency: 'USD', maximumFractionDigits: 4});
const count = new Intl.NumberFormat();
const route = s => `session=${s.link}`;

function node(tag, text, className) {
  const element = document.createElement(tag);
  if (text !== undefined) element.textContent = text;
  if (className) element.className = className;
  return element;
}

function connection(text, live = false) {
  clearTimeout(connectTimer);
  $('repair').hidden = true;
  $('network').hidden = !text;
  if ($('connection').textContent !== text) $('connection').textContent = text;
  $('connection').classList.toggle('live', live);
  $('retry').hidden = true;
}

const search = $('thread-search');
$('search-shortcut').textContent = navigator.platform.startsWith('Mac') ? '⌘ K' : 'Ctrl K';
search.oninput = renderList;
search.onkeydown = event => {
  if (event.isComposing) return;
  if (event.key === 'Enter') {
    event.preventDefault();
    $('sessions').querySelector('.session')?.click();
  } else if (event.key === 'Escape' && search.value) {
    event.preventDefault();
    search.value = '';
    renderList();
  }
};
document.addEventListener('keydown', event => {
  if (!view || event.isComposing || !(event.ctrlKey || event.metaKey) ||
      event.key.toLowerCase() !== 'k' || document.querySelector('dialog[open]')) return;
  event.preventDefault();
  if ($('chooser').hidden) {
    window.addEventListener('hashchange', () => search.select(), {once: true});
    $('threads').click();
  } else search.select();
});

const phases = {
  model: 'Processing', reading: 'Reading files', searching: 'Searching code', editing: 'Editing files',
  executing: 'Running a command', web: 'Searching the web', delegating: 'Starting agents',
  waiting: 'Waiting for results', tool: 'Using a tool', parallel: 'Running multiple tools',
  approval: 'Approve on computer', plan: 'Review plan on computer', question: 'Question on computer',
};

function updateDuration() {
  $('duration').textContent = ['working', 'waiting'].includes(current.state) ? elapsed(current.since) : '';
}

function renderList() {
  const filter = search.value.trim().toLowerCase();
  const groups = new Map();
  for (const s of view.sessions) {
    if (filter && !s.title.toLowerCase().includes(filter)) continue;
    if (!groups.has(s.thread)) {
      const group = node('section', undefined, 'stack');
      group.append(node('h2', s.title || s.thread));
      groups.set(s.thread, group);
    }
    const link = node('a', undefined, 'session panel');
    link.href = '#' + route(s);
    const heading = node('div', undefined, 'row');
    heading.append(node('strong', s.name));
    const meta = node('div', undefined, 'row meta');
    const label = [states[s.state], phases[s.phase]].filter(Boolean).join(': ');
    meta.append(node('span', label, `state ${s.state}`), node('time', time.format(s.updated)));
    const access = s.steer ? 'Can steer' : 'View only';
    link.append(heading, meta, node('span', `${s.history ? 'Conversation' : 'New answers only'}, ${access}`, 'hint'));
    groups.get(s.thread).append(link);
  }
  $('sessions').replaceChildren(...groups.values());
  if (!groups.size) {
    const empty = node('p', filter ? 'No matching threads' : 'No sessions shared yet. Choose a session on your computer.', 'hint');
    empty.setAttribute('role', 'status');
    $('sessions').append(empty);
  }
}

function metric(id, value) {
  const item = $(id);
  item.parentElement.hidden = !value;
  if (item.textContent !== value) item.textContent = value;
}

function elapsed(start) {
  if (!Number.isFinite(start)) return '';
  const seconds = Math.max(0, Math.floor((Date.now() - start) / 1000));
  const minutes = Math.floor(seconds / 60);
  return minutes >= 60 ? `${Math.floor(minutes / 60)}h ${minutes % 60}m` :
    minutes ? `${minutes}m ${seconds % 60}s` : `${seconds}s`;
}

function renderMetrics(metrics) {
  const {cost, startedAt, context, window: capacity, tokens} = metrics ?? {};
  const used = Number.isFinite(context) ? count.format(context) : '';
  const limit = Number.isFinite(capacity) ? count.format(capacity) : '';
  metric('cost', Number.isFinite(cost) ? cost > 0 && cost < .0001 ? '<$0.0001' : usd.format(cost) : '');
  metric('elapsed', elapsed(startedAt));
  const share = capacity > 0 && used ? ` (${Math.round(100 * context / capacity)}%)` : '';
  metric('context', used ? `${used}${limit ? ' / ' + limit : ''} tokens${share}` : limit ? `${limit} tokens max` : '');
  metric('tokens', Number.isFinite(tokens) ? `${count.format(tokens)} tokens` : '');
  $('metrics').hidden = !$('metrics').querySelector('div:not([hidden])');
}

function draftFor(s) {
  const id = route(s);
  if (!drafts.has(id)) drafts.set(id, {text: '', error: '', local: new Map()});
  return drafts.get(id);
}

const sourceText = new WeakMap();
const blocks = new Set(['p', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'blockquote', 'pre', 'ol', 'ul',
  'li', 'table', 'tr', 'th', 'td', 'strong', 'em', 'del', 'span']);

const mobile = matchMedia('(max-width: 899px)');
const info = $('info-dialog');
const settings = $('settings');
function placeSettings() {
  const composer = $('composer');
  if (current?.steer && !composer.hidden) {
    if (settings.parentElement !== composer) composer.prepend(settings);
  } else if (settings.parentElement !== $('navigation')) $('navigation').append(settings);
}
settings.onclick = () => {
  $('full-thread').textContent = $('thread').textContent;
  renderSessionName();
  $('info-expiry').textContent = $('expires').textContent;
  $('info-content').append($('session-info'));
  renderActions();
  info.showModal();
};
$('close-info').onclick = () => info.close();
info.onclose = () => {
  closeRename();
  resetActions();
  document.querySelector('.heading').append($('session-info'));
  for (const id of ['full-thread', 'full-session', 'info-expiry']) $(id).textContent = '';
};

function renderSessionName() {
  $('full-session').textContent = current.name;
  $('rename').hidden = !current.history || !current.steer || current.state === 'disconnected';
  $('rename').disabled = $('save-name').disabled = !current.ticket || !!managing || !!sending || !!answering;
  if ($('rename').hidden) closeRename();
}

function closeRename() {
  $('rename-form').hidden = true;
  $('session-name').value = $('rename-error').textContent = '';
}

$('rename').onclick = () => {
  $('rename-form').hidden = false;
  $('session-name').value = current.name;
  $('session-name').focus();
  $('session-name').select();
};
$('cancel-rename').onclick = closeRename;
$('rename-form').onsubmit = event => {
  event.preventDefault();
  if ($('save-name').disabled || document.hidden || !current?.history || !current.steer) return;
  const name = $('session-name').value.trim();
  if (!name || utf8.encode(name).length > 120) {
    $('rename-error').textContent = 'Enter a name of up to 120 UTF-8 bytes.';
    return;
  }
  if (name === current.name) return closeRename();
  const {session, ticket} = current;
  return manage({op:'rename', session, ticket, name, nonce:crypto.randomUUID()}, () => {
    current.ticket = null;
    fullAt = 0;
    renderSessionName();
    controls();
  }, reply => {
    if (info.open && current?.session === session) {
      if (reply.name === name) closeRename();
      else $('rename-error').textContent = reply.error || 'Name not confirmed. Check this session again.';
    }
  });
};

let selection, managing, catalog = [];
const actionLabels = {switching:'Switching model…', compacting:'Compacting conversation…', switched:'Model switched.', compacted:'Conversation compacted.', failed:'No change confirmed. Check the agent on your computer.'};
const actionBusy = () => ['switching','compacting'].includes(current?.actions?.status);

function resetActions() {
  selection = undefined;
  catalog = [];
  $('models').replaceChildren();
  $('model-filter').value = $('active-model').textContent = $('action-title').textContent = $('action-status').textContent = '';
  $('review-action').hidden = $('picker').hidden = $('more-models').hidden = true;
}

function renderActions() {
  const snapshot = current?.actions;
  $('actions').hidden = !snapshot;
  if (!snapshot) return resetActions();
  const idle = ['idle','finished'].includes(current.state);
  if (!idle || actionBusy() || $('active-model').textContent !== snapshot.model) resetActions();
  $('active-model').textContent = snapshot.model;
  const disabled = !idle || actionBusy() || !!managing || !!sending || !!answering || !canSteer();
  $('choose-model').disabled = $('compact').disabled = $('apply-action').disabled = $('more-models').disabled = disabled;
  $('action-status').textContent = managing ? 'Contacting agent…' : !idle ? 'Available when the session is idle.' :
    selection || !$('picker').hidden ? '' : actionLabels[snapshot.status] || '';
}

function reviewAction(model) {
  selection = {kind:model ? 'switch' : 'compact', model, expected:current.actions.model};
  $('picker').hidden = true;
  $('action-title').textContent = model ? `Switch to ${model}?` : 'Compact this conversation?';
  $('action-warning').textContent = model ? 'Future turns can send this conversation to the selected provider. Pricing may change.' :
    'The agent will summarize earlier context. Some details may be lost and your provider may charge for the summary.';
  $('apply-action').textContent = model ? 'Switch model' : 'Compact';
  $('review-action').hidden = false;
  $('action-status').textContent = '';
  $('cancel-action').focus();
}

function filterModels() {
  const query = $('model-filter').value.trim().toLowerCase();
  const buttons = [];
  for (const model of catalog) {
    if (!model.toLowerCase().includes(query)) continue;
    const button = document.createElement('button');
    button.textContent = model;
    button.disabled = model === current.actions.model;
    button.onclick = () => reviewAction(model);
    buttons.push(button);
  }
  const searching = query && !$('more-models').hidden;
  $('models').replaceChildren(...(buttons.length ? buttons : [searching ? 'Searching…' : 'No matching models.']));
  if (searching && !managing) loadModels();
}

async function manage(message, start, finish) {
  if (managing || sending || answering || document.hidden || !view) return;
  if (view.expires !== null && view.expires <= Date.now()) return denied();
  cancelRequest();
  const controller = request = managing = new AbortController();
  start();
  try {
    const reply = await exchange(device, message, controller);
    if (request !== controller) return;
    request = managing = null;
    finish(reply);
    poll();
  } catch (error) {
    if (controller !== request) return;
    if (error === forbidden) denied();
    else disconnected(error);
  }
}

function act(action) {
  if (!canSteer() || action.expected !== current.actions?.model) return;
  const listing = action.kind === 'models';
  const list = catalog;
  const {session, ticket} = current;
  return manage({op:'action', session, ticket, ...action}, () => {
    if (!listing) {
      current.ticket = null;
      fullAt = 0;
      resetActions();
    }
    renderActions();
    controls();
  }, reply => {
    if (current) controls();
    if (info.open && current?.session === session) {
      renderActions();
      if (listing && reply.result === 'models') {
        if (selection || list !== catalog) return;
        $('action-status').textContent = '';
        catalog.push(...reply.models);
        $('picker').hidden = false;
        $('more-models').hidden = !reply.more;
        filterModels();
      } else {
        $('action-status').textContent = reply.result === 'started' ? actionLabels[action.kind === 'switch' ? 'switching' : 'compacting'] :
          reply.result === 'busy' ? 'Session changed or busy. Check the agent and try again.' :
          reply.result === 'unavailable' ? 'Model unavailable. Choose another model.' : 'Not confirmed. Check the agent before trying again.';
      }
    }
  });
}
$('compact').onclick = () => reviewAction();
function loadModels() {
  return act({kind:'models', expected:current.actions.model, offset:catalog.length});
}
$('choose-model').onclick = $('more-models').onclick = loadModels;
$('model-filter').oninput = filterModels;
$('cancel-action').onclick = () => { resetActions(); renderActions(); };
$('apply-action').onclick = () => act(selection);

const alertsDialog = $('alerts-dialog');
const setupCode = $('setup-code');
const returnCode = $('return-code');
let resumeAlerts = false;
const alertsOrigin = 'https://hf-dwarez-agora-alerts.hf.space';
let alertsWindow, handoff;
$('open-alerts').onclick = () => {
  const params = new URLSearchParams({key:setupCode.value, from:location.origin});
  alertsWindow = window.open(`${alertsOrigin}/#${params}`, '_blank');
  if (!alertsWindow) $('alerts-error').textContent = 'Allow pop-ups to open Agora Alerts.';
};
window.addEventListener('message', event => {
  if (!alertsWindow || event.source !== alertsWindow || event.origin !== alertsOrigin ||
      event.data?.type !== 'agora-subscription' || !(alertsDialog.open || resumeAlerts)) return;
  handoff = event.data.subscription;
  alertsWindow = null;
  if (!document.hidden && view?.alerts) renderAlerts();
});

function clearAlerts() {
  setupCode.value = returnCode.value = '';
  for (const id of ['copy-status', 'alerts-issue', 'alerts-status', 'alerts-error']) $(id).textContent = '';
}

function renderAlerts() {
  const {enabled, key, issue} = view.alerts;
  const code = enabled ? '' : key || '';
  // A full poll must not disturb a selection or an in-progress paste.
  if (setupCode.value !== code) {
    clearAlerts();
    setupCode.value = code;
  }
  $('alerts-state').textContent = enabled ? 'On.' : 'Off.';
  $('alerts-state').classList.toggle('connected', enabled);
  if ($('alerts-issue').textContent !== (issue || '')) $('alerts-issue').textContent = issue || '';
  $('alerts-on').hidden = !enabled;
  $('alerts-off').hidden = enabled;
  $('get-setup-code').hidden = !!code;
  $('alerts-intro').hidden = !!code;
  $('alerts-setup').hidden = !code;
  const busy = !!(managing || sending || answering);
  for (const id of ['get-setup-code', 'enable-alerts', 'test-notification', 'disable-alerts']) $(id).disabled = busy;
  returnCode.readOnly = busy;
  if (handoff && !busy && !document.hidden) {
    const subscription = handoff;
    handoff = null;
    if (code && subscription.applicationServerKey === code) {
      returnCode.value = JSON.stringify(subscription);
      queueMicrotask(() => {
        if (alertsDialog.open && view?.alerts?.key === code) $('alerts-form').requestSubmit();
      });
    }
  }
}

$('notifications').onclick = () => {
  renderAlerts();
  alertsDialog.showModal();
};
$('close-alerts').onclick = () => alertsDialog.close();
alertsDialog.onclose = () => {
  if (!alertsDialog.open) {
    clearAlerts();
    if (!resumeAlerts) alertsWindow = handoff = null;
  }
};

function copyFeedback(code, copied) {
  if (!code || !alertsDialog.open || setupCode.value !== code) return;
  if (!copied) {
    setupCode.focus();
    setupCode.select();
    setupCode.setSelectionRange(0, code.length);
  }
  $('copy-status').textContent = copied ? 'Setup code copied.' : 'Select and copy the setup code above.';
}

$('copy-setup-code').onclick = async () => {
  const code = setupCode.value;
  try {
    await navigator.clipboard.writeText(code);
    copyFeedback(code, true);
  } catch {
    copyFeedback(code, false);
  }
};

function pushAction(action, subscription) {
  const message = {op:'push', action, token:view.alerts.token};
  if (subscription) message.subscription = subscription;
  return manage(message, () => {
    fullAt = 0;
    $('alerts-error').textContent = '';
    $('alerts-status').textContent = 'Contacting Agora…';
    renderAlerts();
  }, reply => {
    if (reply.alerts) view.alerts = reply.alerts;
    if (!alertsDialog.open) return;
    renderAlerts();
    $('alerts-status').textContent = '';
    if (!reply.alerts) {
      $('alerts-error').textContent = reply.error;
    } else if (action === 'test') {
      $('alerts-status').textContent = 'Test queued';
    } else if (action === 'setup') {
      $('open-alerts').focus();
    } else {
      $('alerts-status').textContent = reply.alerts.enabled ? 'Notifications enabled.' : 'Notifications turned off.';
      $(reply.alerts.enabled ? 'test-notification' : reply.alerts.key ? 'copy-setup-code' : 'get-setup-code').focus();
    }
  });
}

$('get-setup-code').onclick = async () => {
  const setup = pushAction('setup').then(() => setupCode.value);
  if (!navigator.clipboard?.write || !window.ClipboardItem) return copyFeedback(await setup, false);
  try {
    // Safari requires starting the write during the tap, before the server replies.
    const text = setup.then(code => {
      if (!code) throw new Error('Setup cancelled');
      return new Blob([code], {type:'text/plain'});
    });
    await Promise.all([text, navigator.clipboard.write([new ClipboardItem({'text/plain':text})])]);
    copyFeedback(await setup, true);
  } catch {
    copyFeedback(await setup, false);
  }
};
$('test-notification').onclick = () => pushAction('test');
$('disable-alerts').onclick = () => pushAction('disable');
$('alerts-form').onsubmit = event => {
  event.preventDefault();
  let subscription;
  try {
    subscription = JSON.parse(returnCode.value);
  } catch {
    $('alerts-error').textContent = 'Paste the complete return code from Agora Alerts.';
    return;
  }
  if (!subscription?.endpoint || !subscription.keys?.auth || !subscription.keys.p256dh ||
      subscription.applicationServerKey !== setupCode.value) {
    $('alerts-error').textContent = 'Use the return code from Agora Alerts for this setup code.';
    return;
  }
  return pushAction('enable', subscription);
};

function positionLatest() {
  if (mobile.matches) $('identity').after($('latest'));
  else $('history-title').after($('latest'));
  if (current && !current.history) (mobile.matches ? $('session-info') : $('activity-heading')).append(copyReply);
  info.close();
}
mobile.onchange = positionLatest;
positionLatest();

function fitKeyboard() {
  const viewport = window.visualViewport;
  const typing = document.body.classList.contains('in-session') && mobile.matches &&
    document.activeElement?.matches('#draft, #question input, #question textarea');
  if (typing && viewport?.scale === 1 && viewport.height < innerHeight - 60) {
    document.body.style.height = `${viewport.height}px`;
    document.body.style.top = `${viewport.offsetTop}px`;
    document.body.classList.add('keyboard');
  } else {
    document.body.classList.remove('keyboard');
    document.body.style.removeProperty('height');
    document.body.style.removeProperty('top');
  }
}
window.visualViewport?.addEventListener('resize', fitKeyboard);
window.visualViewport?.addEventListener('scroll', fitKeyboard);
document.addEventListener('focusin', fitKeyboard);
document.addEventListener('focusout', fitKeyboard);

function messageBody(article, message) {
  sourceText.set(article, message.text);
  if (!message.markdown) return node('p', message.text);
  const body = node('div', undefined, 'markdown');
  let parent = body;
  for (const token of message.markdown) {
    if (typeof token === 'string') {
      parent.append(token);
    } else if (token === null) {
      parent = parent.parentElement;
    } else {
      const [tag, value] = token;
      if (tag === 'code' || tag === 'br' || tag === 'hr') {
        parent.append(node(tag, value));
        continue;
      }
      if (tag === 'task') {
        const check = node('input');
        check.type = 'checkbox';
        check.disabled = true;
        check.checked = value;
        parent.append(check);
        continue;
      }
      let child;
      if (tag === 'a' && /^https?:\/\//i.test(value) && URL.canParse(value)) {
        child = node('a');
        child.href = value;
        child.target = '_blank';
        child.rel = 'noopener noreferrer';
      } else {
        child = node(blocks.has(tag) ? tag : 'span');
        if (tag === 'ol') child.start = value;
      }
      parent.append(child);
      parent = child;
    }
  }
  return body;
}

function renderActivity(draft) {
  const entries = [...current.replies, ...current.receipts];
  const pending = [];
  for (const local of draft.local.values()) {
    const index = entries.findIndex(item => item.nonce === local.nonce);
    if (chat && local.session === chat.session && local.status !== 'uncertain') {
      if (index >= 0) entries.splice(index, 1);
      const article = node('article', undefined, 'message');
      article.dataset.role = 'user';
      article.dataset.status = local.status;
      const heading = node('div', undefined, 'row');
      heading.append(node('strong', 'You'), node('span', statuses[local.status]));
      article.append(heading, node('p', local.body));
      pending.push(article);
    } else if (index < 0) entries.push(local);
  }
  $('outgoing').replaceChildren(...pending);
  entries.sort((a, b) => b.at - a.at || (b.seq ?? 0) - (a.seq ?? 0));
  const replies = new Map(Array.from($('activity').querySelectorAll('.reply'), item => [item.dataset.seq, item]));
  $('activity').replaceChildren(...entries.map(item => {
    const receipt = typeof item.nonce === 'string';
    if (!receipt && replies.has(String(item.seq))) return replies.get(String(item.seq));
    const article = node('article', undefined, receipt ? 'receipt' : 'reply panel');
    if (!receipt) article.dataset.seq = item.seq;
    if (receipt) article.dataset.status = item.status;
    const heading = node('div', undefined, 'row');
    heading.append(node('strong', receipt ? `Instruction: ${statuses[item.status]}` : 'Assistant'), node('time', messageTime(item.at)));
    article.append(heading);
    if (!current.history) article.append(receipt ? node('p', item.body) : messageBody(article, item));
    return article;
  }));
  $('updates').hidden = current.history && !entries.length;
  if (!current.history && !entries.length) $('activity').append(node('p', 'Answers to turns started after sharing will appear here.'));
  if (!current.history) copyReply.hidden = !navigator.clipboard || !current.replies.length;
}

const timeline = $('timeline');
const messages = $('messages');
const copyReply = $('copy-reply');
let copyTimer;

function lastReply() {
  if (!current.history) return $('activity').querySelector('.reply');
  for (let item = messages.lastElementChild; item; item = item.previousElementSibling) {
    if (item.dataset.role === 'assistant') return item;
  }
}

copyReply.onclick = async () => {
  const reply = lastReply();
  if (!reply) return;
  let status;
  try {
    await navigator.clipboard.writeText(sourceText.get(reply));
    status = 'Copied';
  } catch {
    status = 'Select text to copy';
  }
  if (!reply.isConnected) return;
  copyReply.textContent = status;
  clearTimeout(copyTimer);
  copyTimer = setTimeout(() => { copyReply.textContent = 'Copy last reply'; }, 2000);
};

function clearHistory(status) {
  if (messages.firstElementChild) messages.replaceChildren();
  $('outgoing').replaceChildren();
  if ($('history-status').textContent !== status) $('history-status').textContent = status;
  $('earlier').hidden = $('latest').hidden = true;
  copyReply.hidden = true;
  $('earlier').disabled = false;
  if (chat) {
    chat.revision = chat.before = undefined;
    chat.follow = true;
  }
}


function showChat(open) {
  $('conversation').classList.toggle('view-chat', open);
  $('switch-question').textContent = open ? 'Answer' : 'View chat';
}

$('switch-question').onclick = () => showChat(!$('conversation').classList.contains('view-chat'));

function selectHistory() {
  const enabled = current?.history === true;
  const session = enabled && current.state !== 'disconnected' ? current.session : undefined;
  document.body.classList.toggle('reading', enabled);
  document.body.classList.toggle('in-session', !!current);
  $('history').hidden = !enabled;
  $('limited').hidden = !current || enabled || current.state === 'disconnected';
  $('activity-heading').hidden = enabled;
  const heading = enabled || mobile.matches ? $('session-info') : $('activity-heading');
  if (copyReply.parentElement !== heading) heading.append(copyReply);
  if (session !== chat?.session) {
    chat = session ? {session} : undefined;
    clearHistory(session ? 'Waiting for the conversation…' : '');
  }
  if (enabled && !session) $('history-status').textContent = 'Session disconnected. Waiting for a live conversation…';
}

const clockTime = new Intl.DateTimeFormat(undefined, {timeStyle:'short'});
function messageTime(at) {
  return new Date(at).toDateString() === new Date().toDateString() ? clockTime.format(at) : time.format(at);
}

function messageNode(message) {
  const article = node('article', undefined, 'message');
  article.dataset.id = message.id;
  article.dataset.role = message.role;
  const heading = node('div', undefined, 'row');
  const stamp = node('time', messageTime(message.at));
  stamp.title = time.format(message.at);
  heading.append(node('strong', message.role === 'user' ? 'You' : 'Assistant'), stamp);
  article.append(heading, messageBody(article, message));
  if (message.clipped) article.append(node('span', 'Message clipped', 'warning'));
  return article;
}

function jumpToLatest() {
  timeline.scrollTop = timeline.scrollHeight;
  $('latest').hidden = true;
  chat.follow = true;
}

function trackPosition() {
  if (!chat) return;
  chat.follow = timeline.scrollHeight - timeline.clientHeight - timeline.scrollTop < 24;
  $('latest').hidden = chat.follow;
}

function followLatest() {
  if (!timeline.clientHeight) return;
  const selection = window.getSelection();
  if (chat?.follow && (selection?.isCollapsed || !timeline.contains(selection?.anchorNode))) jumpToLatest();
  else trackPosition();
}

$('latest').onclick = jumpToLatest;
timeline.onscroll = trackPosition;
const resize = new ResizeObserver(followLatest);
resize.observe(timeline);
resize.observe(messages);
resize.observe($('outgoing'));

$('earlier').onclick = () => {
  chat.before = messages.firstElementChild.dataset.id;
  $('earlier').disabled = true;
  poll();
};

// The new page must begin with a contiguous suffix ending at our last message.
// Otherwise we missed a page or changed branches; never stitch across a gap.
function mergeLatest(page) {
  let cursor = messages.lastElementChild;
  const end = page.messages.findIndex(m => m.id === cursor?.dataset.id);
  if (end < 0) return false;
  for (let i = end; i >= 0; i--) {
    if (cursor?.dataset.id !== page.messages[i].id) return false;
    cursor = cursor.previousElementSibling;
  }
  if (cursor && !page.more) return false;
  if (!cursor) $('earlier').hidden = !page.more;
  cursor = messages.lastElementChild;
  for (let i = end; i >= 0; i--) {
    const m = page.messages[i];
    const previous = cursor.previousElementSibling;
    if (sourceText.get(cursor) !== m.text || !!cursor.querySelector('.warning') !== m.clipped ||
        cursor.dataset.role !== m.role || cursor.querySelector('time').textContent !== messageTime(m.at)) {
      cursor.replaceWith(messageNode(m));
    }
    cursor = previous;
  }
  for (let i = end + 1; i < page.messages.length; i++) messages.append(messageNode(page.messages[i]));
  return true;
}

function applyHistory(page, before) {
  const task = current.state === 'working' && page?.session === chat.session ? page.task : undefined;
  if (chat.task !== task) {
    chat.task = task;
    renderMode();
  }
  applyQuestion(page?.session === chat.session && !page.unavailable ? page.question : undefined);
  if (!page || page.session !== chat.session || page.unavailable) {
    return clearHistory('No live conversation available. Retrying…');
  }
  if (page.reset) return clearHistory('Conversation changed. Reloading…');
  if (page.unchanged || (!before && page.revision === chat.revision)) return;
  if (before) {
    const first = messages.firstElementChild;
    if (page.before !== before || first?.dataset.id !== before) return clearHistory('Conversation changed. Reloading…');
    const top = first.getBoundingClientRect().top;
    messages.prepend(...page.messages.map(messageNode));
    copyReply.hidden = !navigator.clipboard || !lastReply();
    $('earlier').hidden = !page.more;
    $('earlier').disabled = false;
    chat.before = undefined;
    timeline.scrollTop += first.getBoundingClientRect().top - top;
    trackPosition();
    return;
  }
  const draft = draftFor(current);
  if (draft.local.size) {
    for (const message of page.messages) {
      if (message.role !== 'user') continue;
      for (const [nonce, local] of draft.local) {
        if (local.session === chat.session && local.status !== 'uncertain' &&
            message.at >= local.at && message.text === local.body) {
          draft.local.delete(nonce);
          break;
        }
      }
    }
    renderActivity(draft);
  }
  $('history-status').textContent = page.messages.length ? '' : 'No messages yet.';
  chat.revision = page.revision;
  const previous = messages.lastElementChild;
  const merged = mergeLatest(page);
  if (!merged) {
    chat.before = undefined;
    $('earlier').disabled = false;
    $('earlier').hidden = !page.more;
    messages.replaceChildren(...page.messages.map(messageNode));
    jumpToLatest();
  } else followLatest();
  const last = messages.lastElementChild;
  if (chat.follow && last && last !== previous && last.dataset.role === 'assistant' &&
      last.offsetHeight > timeline.clientHeight && timeline.clientHeight) {
    timeline.scrollTop += last.getBoundingClientRect().top - timeline.getBoundingClientRect().top;
    trackPosition();
  }
  copyReply.hidden = !navigator.clipboard || !lastReply();
}

// Render protocol data as text and native controls only. Keep the readers with
// their controls: field names are arbitrary, not DOM ids or form properties.
function choices(group, field) {
  const many = field.type === 'checkbox';
  const boolean = field.type === 'boolean';
  const options = field.options ?? [{label: 'Yes', value: 'true'}, {label: 'No', value: 'false'}];
  function choice(label, value) {
    const input = node('input');
    input.type = many ? 'checkbox' : 'radio';
    input.name = field.name;
    input.value = value;
    const row = node('label', undefined, 'choice');
    row.append(input, node('span', label));
    group.append(row);
    return input;
  }
  const inputs = options.map(option => {
    const input = choice(option.label, option.value);
    input.disabled = !!option.disabled;
    input.checked = !input.disabled && (option.selected ?? option.value === field.value);
    return input;
  });
  let other, text;
  if (field.other) {
    other = choice('Other', '');
    other.className = 'other-toggle';
    text = node('input', undefined, 'other-text');
    text.placeholder = 'Your answer';
    text.setAttribute('aria-label', 'Other answer');
    text.required = true;
    text.pattern = '.*\\S.*';
    text.oninput = () => {
      const match = options.some(option => option.value === text.value.trim());
      text.setCustomValidity(match ? 'Choose the matching option or enter a different answer.' : '');
    };
    text.hidden = text.disabled = true;
    group.append(text);
    group.onchange = () => {
      text.hidden = text.disabled = !other.checked;
    };
  }
  if (!many && !field.required) {
    const skip = choice('Skip', '');
    skip.checked = !inputs.some(input => input.checked);
  }
  return () => {
    const values = inputs.filter(input => input.checked && !input.disabled).map(input => input.value);
    if (other?.checked) values.push(text.value.trim());
    if (many && inputs.length > 1) return values;
    return boolean && values.length ? values[0] === 'true' : values[0];
  };
}

function buildField(parent, field) {
  const group = node('fieldset', undefined, 'field');
  group.dataset.name = field.name;
  group.dataset.type = field.type;
  const title = field.label + (field.required ? ' (required)' : '');
  parent.append(group);
  if (['radio', 'checkbox', 'boolean'].includes(field.type)) {
    group.append(node('legend', title));
    return choices(group, field);
  }
  const select = field.type === 'select' || field.type === 'multiple';
  const input = node(select ? 'select' : field.type === 'textarea' ? 'textarea' : 'input');
  input.name = field.name;
  input.required = !!field.required;
  const label = node('label', title);
  label.append(input);
  group.append(label);
  if (select) {
    input.multiple = field.type === 'multiple';
    const empty = node('option', field.placeholder || 'Choose an option');
    empty.value = '';
    if (!input.multiple) input.append(empty);
    for (const option of field.options) {
      const item = node('option', option.label);
      item.value = option.value;
      item.disabled = !!option.disabled;
      item.selected = !item.disabled && (option.selected ?? option.value === field.value);
      input.append(item);
    }
    return () => {
      const selected = Array.from(input.selectedOptions, item => item.value);
      return input.multiple ? selected : input.selectedOptions[0] === empty ? undefined : selected[0];
    };
  }
  if (field.type === 'number') {
    input.type = 'number';
    input.step = 'any';
  }
  input.placeholder = field.placeholder ?? '';
  input.value = field.value ?? '';
  return () => field.type === 'number' ? input.value === '' ? undefined : input.valueAsNumber : input.value;
}

function canAnswer(target) {
  return current?.steer && current.history && chat?.session === target.session &&
    current.link === target.link && location.hash === '#' + route(current);
}

// A transient pause detaches the draft. Only a fresh conversation response
// confirming the same session, permissions and question id may reattach it.
function hideQuestion(keepDraft = false) {
  if (!question) return;
  $('ask').hidden = true;
  $('question-fields').replaceChildren();
  $('question-intro').textContent = $('answer-error').textContent = '';
  if (!keepDraft) question = undefined;
}

function answerControls() {
  $('question-fields').disabled = $('answer').disabled = !!answering;
  $('answer').textContent = answering ? 'Submitting…' : 'Submit answer';
  $('answer-error').textContent = question.error;
}

function applyQuestion(next) {
  if (!next || next.id === chat.answered || !current.steer) {
    if (!question) return;
    hideQuestion();
  } else {
    if (question?.id === next.id && !$('ask').hidden) return;
    if (question?.id !== next.id) {
      const content = node('div', undefined, 'stack');
      const fields = next.fields.map(field => ({
        name: field.name, type: field.type, required: field.required, read: buildField(content, field),
      }));
      question = {session: current.session, link: current.link, id: next.id, fields, content, error: ''};
      chat.notice = '';
    }
    $('question-intro').textContent = next.intro ?? '';
    $('question-fields').replaceChildren(question.content);
    $('ask').hidden = false;
    showChat(false);
    info.close();
    $('controls').scrollTop = 0;
    $('question-body').scrollTop = 0;
    answerControls();
  }
  renderMode();
}

$('question').addEventListener('submit', async event => {
  event.preventDefault();
  if (!question || answering || sending || document.hidden || $('ask').hidden || !canAnswer(question)) return;
  if (view.expires !== null && view.expires <= Date.now()) return denied();
  const data = Object.create(null);
  for (const field of question.fields) {
    const value = field.read();
    if (field.required && (value === undefined || (Array.isArray(value) && !value.length) ||
        (typeof value === 'string' && !value.trim() && (field.type === 'text' || field.type === 'textarea')))) {
      $('answer-error').textContent = 'Answer all required questions.';
      return;
    }
    if (value !== undefined) data[field.name] = value;
  }
  if (utf8.encode(JSON.stringify(data)).length > 12 * 1024) {
    $('answer-error').textContent = 'Shorten your answers to fit within 12 KiB.';
    return;
  }
  cancelRequest();
  const target = answering = question;
  const controller = request = new AbortController();
  target.error = '';
  answerControls();
  try {
    const result = await exchange(device, {op: 'answer', session: target.session, id: target.id, data}, controller);
    if (controller !== request) return;
    if (result.ok !== true && typeof result.error !== 'string') throw new Error('Missing answer status');
    answering = request = null;
    if (question === target && canAnswer(target)) {
      chat.answerState = current.state;
      if (result.ok === true) {
        chat.answered = target.id;
        chat.notice = 'Answer accepted.';
        hideQuestion();
      } else {
        chat.notice = 'Check the conversation before answering again.';
        target.error = `${result.error} ${chat.notice}`;
        answerControls();
      }
    }
    render();
    poll();
  } catch (error) {
    if (controller !== request) return;
    if (error === forbidden) denied();
    else disconnected(error);
  }
});

function canSteer() {
  return !actionBusy() && current.steer === true && typeof current.ticket === 'string' && current.ticket.length > 0 &&
    ['idle', 'working', 'finished', 'connected'].includes(current.state);
}

function controls() {
  const draft = draftFor(current);
  const body = draft.text.trim();
  const uncertain = r => r.status === 'uncertain' && r.body === body;
  let warning = '';
  if (body.includes('\0') || utf8.encode(body).length > 4096) warning = 'Use at most 4,096 UTF-8 bytes and no null characters.';
  else if (current.receipts.some(uncertain) || [...draft.local.values()].some(uncertain)) {
    warning = 'Delivery uncertain. Check the terminal before writing another instruction. Nothing will be resent.';
  }
  $('feedback').textContent = warning || draft.error;
  $('draft').readOnly = !!sending || !!answering || !!managing || !current.steer;
  placeSettings();
  $('send').querySelector('span').textContent = sending ? 'Sending…' : 'Steer session';
  $('send').setAttribute('aria-label', sending ? 'Sending…' : 'Steer session');
  $('send').setAttribute('aria-busy', String(!!sending));
  $('send').disabled = $('draft').readOnly || !$('ask').hidden || !body || !!warning || !canSteer() || !fullAt;
}

function renderMode() {
  const asking = !$('ask').hidden;
  const waiting = current.state === 'waiting';
  if (chat?.notice && (!current.steer || chat.answerState !== current.state)) chat.notice = '';
  const label = asking ? 'Waiting for your answer' : actionBusy() ? actionLabels[current.actions.status] : states[current.state];
  if (info.open) renderActions();
  const phase = asking || actionBusy() ? '' : (current.state === 'working' && chat?.task) ||
    phases[current.phase] || (waiting ? 'Input needed on computer' : '');
  if ($('state').textContent !== label) $('state').textContent = label;
  if ($('phase').textContent !== phase) $('phase').textContent = phase;
  $('state').className = `state ${asking ? 'waiting' : actionBusy() ? 'working' : current.state}`;
  $('switch-question').hidden = !asking;
  $('readonly').hidden = current.steer;
  updateDuration();
  $('notice').textContent = chat?.notice || '';
  $('permission').textContent = asking ? 'Answer here or on your computer. Approvals stay on your computer.' :
    waiting ? 'Check your computer. Approvals and plans can only be handled there.' :
    !current.steer ? 'This browser cannot send instructions or answer questions.' : !canSteer() ? 'Steering unavailable' :
    current.state !== 'working' ? 'Send a follow-up to start a turn.' : 'Steer this session. Approvals stay on your computer.';
  $('composer').hidden = asking || (!current.steer && !draftFor(current).text);
  $('controls').hidden = !asking && $('composer').hidden;
  controls();
}

function render() {
  const target = new URLSearchParams(location.hash.slice(1));
  const detail = target.has('thread') || target.has('session');
  const previous = current;
  current = view?.sessions.find(s => s.link === target.get('session'));
  if (previous?.session !== current?.session || previous?.link !== current?.link ||
      previous?.history !== current?.history) {
    info.close();
    $('activity').replaceChildren();
    $('limited').open = false;
  }
  selectHistory();
  if (view && question && !canAnswer(question)) hideQuestion();
  renderMetrics(current?.metrics);
  $('workspace').hidden = !view;
  $('expires').textContent = !view ? '' : view.expires === null ? 'Paired until revoked' : `Access expires ${time.format(view.expires)}`;
  if (info.open) $('info-expiry').textContent = $('expires').textContent;
  $('chooser').hidden = detail;
  $('notifications').hidden = !view?.alerts;
  if (alertsDialog.open) {
    if (detail || !view?.alerts) {
      alertsDialog.close();
      clearAlerts();
    } else renderAlerts();
  }
  if (view && resumeAlerts) {
    resumeAlerts = false;
    if (!detail && view.alerts) $('notifications').click();
  }
  if (detail || !view) search.value = '';
  $('detail').hidden = !detail;
  $('missing').hidden = !!current;
  settings.hidden = !current;
  $('conversation').hidden = !current;
  if (view && !detail) renderList();
  else $('sessions').replaceChildren();
  if (!current) {
    for (const id of ['thread', 'session', 'state', 'phase', 'duration', 'updated', 'permission', 'feedback', 'activity']) $(id).replaceChildren();
    $('draft').value = '';
    $('send').disabled = true;
    return;
  }
  $('thread').textContent = current.title || current.thread;
  $('session').textContent = current.name;
  if (info.open) renderSessionName();
  $('updated').textContent = `Updated ${time.format(current.updated)}`;
  $('gap').hidden = current.history || !current.gap;
  const draft = draftFor(current);
  if ($('draft').value !== draft.text) $('draft').value = draft.text;
  renderMode();
  renderActivity(draft);
}

// There is only one operation in flight. A late view cannot restore a spent ticket.
function cancelRequest() {
  clearTimeout(pollTimer);
  request?.abort();
  request = null;
  if (sending) {
    sending.receipt.status = 'uncertain';
    sending.draft.text = sending.receipt.body;
  }
  if (answering) answering.error = 'Delivery uncertain. Check the conversation before answering again.';
  sending = answering = managing = null;
}

function clearView(keepDraft = false) {
  cancelRequest();
  hideQuestion(keepDraft);
  clearTimeout(expiryTimer);
  // Switching to the Home Screen app pauses Remote. Remember only the open dialog.
  resumeAlerts = keepDraft && document.hidden && (resumeAlerts || alertsDialog.open);
  view = null;
  fullAt = 0;
  $('pending').hidden = true;
  $('check').textContent = '';
  render();
}

function pairAgain() {
  stopped = true;
  clearView();
  connection('');
  $('resume').hidden = false;
  $('problem').textContent = 'Open Remote on your computer and choose Pair a browser. A new pairing replaces this browser’s saved key.';
  $('setup').hidden = false;
}

$('repair').onclick = pairAgain;

function denied() {
  pairAgain();
  connection('Access ended');
  $('resume').hidden = true;
  $('problem').textContent = 'This pairing ended. Open Remote on your computer and choose Pair a browser to get a new code.';
}

function disconnected(error) {
  const uncertain = answering || [...drafts.values()].some(draft => [...draft.local.values()].some(r => r.status === 'uncertain'));
  clearView(true);
  connection(error === signIn ? 'Sign-in required' : 'Reconnecting…');
  $('problem').textContent = (uncertain ? 'Delivery uncertain. Nothing will be resent. ' : '') +
    (error === signIn ? 'Sign in to Hugging Face and reopen the private Space. Your pairing is still saved.' :
      'Check that your computer is awake and connected. After a service restart, this browser reconnects automatically.');
  $('repair').hidden = error === signIn;
  $('retry').hidden = false;
  pollTimer = setTimeout(poll, retryDelay);
  retryDelay = Math.min(30000, retryDelay * 2);
}

function pending() {
  connection('Awaiting approval');
  $('check').textContent = device.check;
  $('pending').hidden = false;
}

function scheduleExpiry(remaining) {
  // A 30-day grant outlives the signed 32-bit timeout limit.
  expiryTimer = setTimeout(() => {
    const left = view.expires - Date.now();
    if (left > 0) scheduleExpiry(left);
    else denied();
  }, Math.min(remaining, 2147483647));
}

function applyView(result, started, target, before) {
  if (result.pending === true) {
    if (result.check !== device.check) return denied();
    clearView();
    pending();
  } else {
    if (result.unchanged !== true) {
      if (!Array.isArray(result.sessions) || (result.expires !== null && !Number.isFinite(result.expires))) throw new Error('Invalid view');
      view = {sessions: result.sessions, expires: result.expires, revision: result.revision, alerts: result.alerts};
      fullAt = started;
      for (const s of view.sessions) {
        const draft = drafts.get(route(s));
        if (!draft) continue;
        for (const [nonce, local] of draft.local) {
          const receipt = s.receipts.find(item => item.nonce === nonce);
          if (!receipt) {
            if (local.status !== 'uncertain') draft.local.delete(nonce);
            continue;
          }
          if (local.status === 'uncertain' && ['open', 'acked'].includes(receipt.status) &&
              draft.text.trim() === local.body) draft.text = '';
          if (s.history && local.session === s.session && ['open', 'acked'].includes(receipt.status)) {
            local.status = receipt.status;
            local.at = receipt.at;
          } else draft.local.delete(nonce);
        }
      }
    } else if (!view || !fullAt) throw new Error('Missing view');
    if (view.expires !== null && view.expires <= Date.now()) return denied();
    if (result.unchanged !== true) {
      clearTimeout(expiryTimer);
      if (view.expires !== null) scheduleExpiry(view.expires - Date.now());
    }
    $('pending').hidden = true;
    $('check').textContent = '';
    connection('Connected', true);
    if (result.unchanged !== true) {
      if (location.hash && !view.sessions.some(s => location.hash === '#' + route(s))) {
        history.replaceState(null, '', location.pathname + location.search);
        syncLink();
      }
      render();
    }
    else if (current) {
      updateDuration();
      if (current.metrics) metric('elapsed', elapsed(current.metrics.startedAt));
    }
    if (chat && (chat === target || (!target && result.conversation?.session === chat.session))) {
      applyHistory(result.conversation, before);
      target = chat;
    }
  }
  $('problem').textContent = '';
  retryDelay = 2000;
  // Fetch a newly granted session, a queued older page, or the tail after paging.
  const immediate = !info.open && chat && (chat !== target || chat.before || before);
  const recent = current?.receipts.some(r => r.status === 'open' ||
    (r.status === 'acked' && draftFor(current).local.has(r.nonce) && Date.now() - r.at < 5000));
  const delay = recent ? 250 : current?.state === 'working' ? 450 : current ? 1200 : retryDelay;
  pollTimer = setTimeout(poll, immediate ? 0 : delay);
}

async function poll() {
  if (!device || stopped || document.hidden || request) return;
  clearTimeout(pollTimer);
  $('retry').hidden = true;
  const controller = request = new AbortController();
  const started = Date.now();
  // Refresh even an unchanged session before its 30-second steering ticket ages out.
  const since = fullAt && started - fullAt < 20000 ? view.revision : undefined;
  try {
    const target = info.open ? undefined : chat;
    const before = target?.before;
    const conversation = target && {session: target.session, before, since: before ? undefined : target.revision};
    const link = !view ? new URLSearchParams(location.hash.slice(1)).get('session') : undefined;
    const result = await exchange(device, {op: 'view', since, conversation, link}, controller);
    if (controller !== request) return;
    applyView(result, started, target, before);
    request = null;
  } catch (error) {
    if (controller !== request) return;
    if (error === forbidden) denied();
    else disconnected(error);
  }
}

$('draft').oninput = () => {
  const draft = draftFor(current);
  draft.text = $('draft').value;
  draft.error = '';
  controls();
};


$('composer').onsubmit = async event => {
  event.preventDefault();
  if (!current || sending || document.hidden || $('send').disabled) return;
  if (view.expires !== null && view.expires <= Date.now()) return denied();
  if (Date.now() - fullAt >= 30000) {
    fullAt = 0;
    controls();
    cancelRequest();
    return poll();
  }
  cancelRequest();
  fullAt = 0;
  const {session, ticket} = current;
  const draft = draftFor(current);
  const body = draft.text.trim();
  const nonce = crypto.randomUUID();
  const receipt = {nonce, body, session, status: 'sending', at: Date.now()};
  sending = {receipt, draft};
  draft.error = '';
  draft.text = $('draft').value = '';
  draft.local.set(nonce, receipt);
  const controller = request = new AbortController();
  controls();
  renderActivity(draft);
  if (chat) jumpToLatest();
  try {
    const answer = await exchange(device, {op: 'steer', session, ticket, nonce, body}, controller);
    if (controller !== request) return;
    if (answer.ok === true) {
      receipt.status = 'open';
    } else if (typeof answer.error === 'string') {
      draft.local.delete(nonce);
      draft.text = body;
      draft.error = answer.error;
    } else throw new Error('Missing receipt');
    sending = request = null;
    render();
    poll();
  } catch (error) {
    if (controller !== request) return;
    if (error === forbidden) denied();
    else disconnected(error);
  }
};

function resume() {
  if (!device || stopped || document.hidden || request) return;
  connection('Connecting…');
  connectTimer = setTimeout(() => {
    connection('Waiting for computer');
    $('problem').textContent = 'Waiting for Agora to reconnect. Check Remote on your computer if this continues.';
    $('repair').hidden = false;
  }, 3000);
  poll();
}

function pause() {
  if (!device || stopped) return;
  clearView(true);
  connection('Paused');
}

function start() {
  $('forget').hidden = !device;
  $('setup').hidden = !!device;
  stopped = !!device && invited;
  $('resume').hidden = !stopped;
  if (stopped) pairAgain();
  else if (device) resume();
}

$('resume').onclick = () => {
  invited = false;
  $('code').value = '';
  $('problem').textContent = '';
  start();
};

$('setup').onsubmit = async event => {
  event.preventDefault();
  if ((device && !stopped) || $('pair').disabled) return;
  const name = $('name').value.trim();
  const input = $('code').value.trim();
  const code = input.includes('#') ? new URLSearchParams(input.slice(input.indexOf('#') + 1)).get('pair') : input;
  if (!code || !/^[\w-]{43}$/.test(code) || encode(decode(code)) !== code) {
    $('problem').textContent = 'Paste the full pairing code or QR link from your computer.';
    return;
  }
  if (!name || /\p{Cc}/u.test(name) || utf8.encode(name).length > 64) {
    $('problem').textContent = 'Use a browser name of 1–64 UTF-8 bytes without control characters.';
    return;
  }
  $('problem').textContent = '';
  const controls = ['pair','code','name','resume','forget'].map($);
  for (const control of controls) control.disabled = true;
  $('pair').textContent = 'Pairing…';
  try {
    const raw = random(32);
    const next = await credential(raw);
    const result = await exchange(await credential(decode(code)), {op: 'pair', name, key: encode(raw)}, new AbortController());
    if (result.ok !== true || typeof result.check !== 'string' || !/^\d{6}$/.test(result.check)) throw forbidden;
    next.check = result.check;
    try {
      await storage(store => device ? store.put(next, 'device') : store.add(next, 'device'));
      $('storage').hidden = true;
    } catch {
      $('storage').hidden = false;
    }
    if (device) {
      channel?.postMessage(device.id);
      drafts.clear();
      history.replaceState(null, '', location.pathname + location.search);
      syncLink();
    }
    device = next;
    stopped = invited = false;
    $('resume').hidden = true;
    $('setup').reset();
    $('setup').hidden = true;
    $('forget').hidden = false;
    pending();
    poll();
  } catch (error) {
    $('problem').textContent = error === forbidden ? 'Invalid, used or expired code. Get a new one on your computer.' :
      error === signIn ? 'Sign in to Hugging Face and reopen the private Space.' :
      'Could not confirm pairing. Check your connection and computer, then request a new code if needed.';
  } finally {
    for (const control of controls) control.disabled = false;
    $('pair').textContent = 'Pair browser';
  }
};

function forget() {
  clearView();
  device = null;
  drafts.clear();
  $('forget-dialog').close();
  $('problem').textContent = '';
  connection('');
  history.replaceState(null, '', location.pathname + location.search);
  syncLink();
  start();
}

$('forget').onclick = () => $('forget-dialog').showModal();
$('cancel').onclick = () => $('forget-dialog').close();
$('confirm-forget').onclick = async () => {
  $('confirm-forget').disabled = true;
  try {
    if ($('storage').hidden) await storage(store => store.delete('device'));
    channel?.postMessage(device.id);
    forget();
  } catch {
    $('forget-dialog').close();
    $('problem').textContent = 'Could not remove the key. Clear site data and revoke access on your computer.';
  } finally {
    $('confirm-forget').disabled = false;
  }
};
if (channel) channel.onmessage = event => {
  if (device && event.data === device.id) forget();
};

$('retry').onclick = poll;
document.addEventListener('visibilitychange', () => document.hidden ? pause() : resume());
window.addEventListener('pagehide', pause);
window.addEventListener('pageshow', event => { if (event.persisted) resume(); });
window.addEventListener('online', resume);
window.addEventListener('offline', () => { if (device && !stopped && !document.hidden) disconnected(); });
window.addEventListener('hashchange', () => {
  if (question && location.hash !== '#' + route(question)) hideQuestion();
  if (takeInvite()) {
    pause();
    invited = true;
    start();
  } else if (view) {
    if (!location.hash || view.sessions.some(s => location.hash === '#' + route(s))) syncLink();
    const previous = chat;
    render();
    window.scrollTo(0, 0);
    if (chat !== previous && !sending && !answering) {
      cancelRequest();
      poll();
    }
  }
});

async function init() {
  if (!crypto.subtle || !crypto.randomUUID) {
    $('problem').textContent = 'Open this Space over HTTPS in a browser with Web Crypto support.';
    return;
  }
  try {
    device = await storage(store => store.get('device'));
  } catch {
    $('storage').hidden = false;
  }
  start();
}
init();
