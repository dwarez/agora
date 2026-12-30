const messages = new Map([
  ['finished', 'Turn finished'],
  ['input', 'Input needed'],
  ['test', 'Notifications enabled'],
]);

// Match the original string, not a URL parser's normalized path. Space names
// follow the same rules as Remote setup; only real events link to a session.
function validTarget(data) {
  if (!messages.has(data?.event) || typeof data.url !== 'string') return false;
  const match = /^https:\/\/huggingface\.co\/spaces\/([\w.-]{1,96})\/([\w.-]{1,96})(#session=[a-f0-9]{32})?$/.exec(data.url);
  if (!match || !!match[3] !== (data.event !== 'test')) return false;
  const invalid = /^[.-]|[.-]$|--|\.\.|\.git$/;
  return !invalid.test(match[1]) && !invalid.test(match[2]);
}

self.addEventListener('push', push => {
  let data;
  try { data = push.data?.json(); } catch { return; }
  if (!validTarget(data)) return;
  const {event, url} = data;
  push.waitUntil(self.registration.showNotification('Agora', {
    body: messages.get(event),
    icon: './icon-192.png',
    data: {event, url},
  }));
});

self.addEventListener('notificationclick', click => {
  const {notification} = click;
  notification.close();
  if (validTarget(notification.data)) click.waitUntil(self.clients.openWindow(notification.data.url));
});
