const $ = id => document.getElementById(id);
let registration;
let subscription;
const params = new URLSearchParams(location.hash.slice(1));
const source = params.get('from');
const offered = params.get('key');
if (location.hash) history.replaceState(null, '', location.pathname);
const linked = window.opener && /^https:\/\/[a-z0-9-]+\.hf\.space$/.test(source) && setupKey(offered || '');
if (linked) {
  $('code').value = offered;
  $('hint').textContent = `Only enable notifications if you trust ${source}.`;
}
let permission;

function encode(buffer) {
  return btoa(String.fromCharCode(...new Uint8Array(buffer)))
    .replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
}

function setupKey(code) {
  if (!/^[\w-]{87}$/.test(code)) return null;
  const raw = atob(code.replaceAll('-', '+').replaceAll('_', '/'));
  const bytes = Uint8Array.from(raw, c => c.charCodeAt(0));
  return bytes[0] === 4 && encode(bytes) === code ? bytes : null;
}

function show(current) {
  subscription = current;
  permission = Notification.permission;
  const blocked = permission === 'denied';
  $('copied').textContent = '';
  $('permission').hidden = !blocked;
  $('subscription').hidden = !current;
  $('setup').hidden = blocked || !!current;
  $('result').value = '';
  if (!current) return;

  $('code').value = '';
  // Use only the key bound to this subscription, including after a reload.
  const key = current.options.applicationServerKey;
  $('finish').hidden = blocked || !key;
  if (blocked) return;
  if (!key) {
    $('problem').textContent = 'This subscription has no setup key. Disable it here and set up again.';
    return;
  }
  $('result').value = JSON.stringify({
    endpoint: current.endpoint,
    keys: {auth: encode(current.getKey('auth')), p256dh: encode(current.getKey('p256dh'))},
    applicationServerKey: encode(key),
  });
}

$('setup').addEventListener('submit', async event => {
  event.preventDefault();
  $('status').textContent = '';
  const applicationServerKey = setupKey($('code').value.trim());
  if (!applicationServerKey) {
    $('problem').textContent = 'Paste the full setup code from Notifications in Remote.';
    $('code').focus();
    return;
  }
  $('problem').textContent = '';
  $('enable').disabled = $('code').disabled = true;
  try {
    // Ask from the tap itself, before any asynchronous service worker work.
    const decision = await Notification.requestPermission();
    if (decision === 'denied') return show(null);
    if (decision !== 'granted') {
      $('problem').textContent = 'Allow notifications to continue setup.';
      return;
    }
    $('status').textContent = 'Subscribing…';
    show(await registration.pushManager.subscribe({userVisibleOnly: true, applicationServerKey}));
    if (linked && window.opener && offered === encode(applicationServerKey) && $('result').value) {
      window.opener.postMessage({type:'agora-subscription', subscription:JSON.parse($('result').value)}, source);
      window.close();
    }
  } catch (error) {
    if (Notification.permission === 'denied') show(null);
    else if (error.name === 'InvalidStateError') $('problem').textContent = 'A different subscription exists. Reopen this app to manage it.';
    else $('problem').textContent = 'Could not subscribe. Check the setup code, connection and notification settings, then try again.';
  } finally {
    $('status').textContent = '';
    $('enable').disabled = $('code').disabled = false;
  }
});

$('copy').addEventListener('click', async () => {
  const field = $('result');
  $('problem').textContent = '';
  $('status').textContent = '';
  try {
    await navigator.clipboard.writeText(field.value);
    $('copied').classList.remove('warning');
    $('copied').textContent = 'Return code copied.';
  } catch {
    field.focus();
    field.select();
    field.setSelectionRange(0, field.value.length);
    $('copied').classList.add('warning');
    $('copied').textContent = 'Clipboard unavailable. Select all of the return code and copy it manually.';
  }
});

$('disable').addEventListener('click', async () => {
  $('problem').textContent = '';
  $('status').textContent = 'Unsubscribing…';
  $('disable').disabled = $('copy').disabled = true;
  try {
    await subscription.unsubscribe();
    show(await registration.pushManager.getSubscription());
    $('status').textContent = subscription ? '' : 'Disabled on this device. Also disable notifications in Remote.';
    if (subscription) $('problem').textContent = 'A subscription is still active. Reopen this app to manage it.';
  } catch {
    $('status').textContent = '';
    $('problem').textContent = 'Could not confirm removal. Check your connection and reopen this app.';
  } finally {
    $('disable').disabled = $('copy').disabled = false;
  }
});

async function start() {
  if (!isSecureContext || window !== window.top) {
    $('problem').textContent = 'Open Agora Alerts directly over HTTPS.';
    return;
  }
  const standalone = navigator.standalone || matchMedia('(display-mode: standalone)').matches;
  const ios = /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
  if (ios && !standalone) {
    $('install').textContent = 'On iOS or iPadOS 16.4 or later, open this page in Safari. Tap Share → Add to Home Screen, leave Open as Web App on, then tap Add. Open Agora Alerts from your Home Screen to continue.';
    $('install').hidden = false;
    return;
  }
  if (!navigator.serviceWorker || !window.PushManager || !window.Notification) {
    $('problem').textContent = 'Web Push is unavailable here. Use Chrome on Android or a Home Screen web app on iOS or iPadOS 16.4 or later.';
    return;
  }
  if (!standalone && /Android/.test(navigator.userAgent)) {
    $('install').textContent = 'For quick access on Android, use the browser menu → Add to Home screen → Install, then open Agora Alerts.';
    $('install').hidden = false;
  }
  $('status').textContent = 'Checking this device…';
  try {
    registration = await navigator.serviceWorker.register('./sw.js');
    await navigator.serviceWorker.ready;
    show(await registration.pushManager.getSubscription());
    // Launching a Home Screen app again can resume it after a settings change.
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden && !$('enable').disabled && !$('disable').disabled && Notification.permission !== permission) {
        location.reload();
      }
    });
  } catch {
    $('problem').textContent = 'Could not check notifications. Check your connection and browser settings, then reopen this app.';
  } finally {
    $('status').textContent = '';
  }
}

start();
