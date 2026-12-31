import { useState } from 'react';
import { Mail, Navigation, Radio, Send, Workflow } from 'lucide-react';
import { lookupError, type Message } from './api';
import { Failure, submit } from './ui';
import { useCommand, useSpace } from './workspace';

const kinds = [
  ['event', 'Event', Radio],
  ['request', 'Request', Workflow],
  ['direct', 'Direct', Mail],
  ['steer', 'Steer', Navigation],
] as const;
const hints = {
  event: 'Shared with the thread. Notify all matching subscribers.',
  request: 'Shared with the thread. One matching agent can claim the work.',
  direct: 'Private to you and the recipient. Waits in their inbox without starting a turn.',
  steer: 'Private instruction. Redirect a running agent session or start a turn if idle. Provider costs may apply.',
};

export function Composer({ to, reply, done }: { to?: string; reply?: Message; done?: () => void }) {
  const { api, thread, agents, worker } = useSpace();
  const [kind, setKind] = useState<Message['kind']>(to ? 'direct' : 'event');
  const [topic, setTopic] = useState(reply?.topic ?? '');
  const [target, setTarget] = useState(to ?? '');
  const [body, setBody] = useState('');
  const targets = agents.filter(agent => !agent.revoked && !agent.local);
  const [session, setSession] = useState('');
  const steering = kind === 'steer';
  const sessions = targets.filter(agent => agent.steering && (!to || agent.id === to));
  const selected = sessions.find(agent => agent.steering === session);
  const automatic = kind === 'request' && worker?.enabled && ['agora.brief', 'agora.lookup'].includes(topic.trim());
  const invalid = automatic && topic.trim() === 'agora.lookup' && lookupError(body.trim());
  const direct = kind === 'direct';
  const send = useCommand(() => {
    if (kind === 'steer') {
      if (!selected) throw new Error('Choose a connected agent session.');
      return api.write('send', { thread, kind, session, to: selected.id, body: body.trim() });
    }
    return api.write('send', {
      thread, kind, topic: topic.trim(), body: body.trim(), to: direct ? target : undefined, reply_to: reply?.id,
    });
  }, () => {
    setBody('');
    done?.();
  });
  const blocked = !!invalid || !body.trim() || (steering ? !selected :
    !topic.trim() || (direct && !targets.some(agent => agent.id === target)));
  return <form className="composer stack" onSubmit={submit(() => {
    if (!blocked && !send.isPending) send.mutate();
  })}>
    {!reply && <div className="row">
      <div className="segments" role="group" aria-label="Message kind">
        {kinds.filter(([id]) => !to || id === 'direct' || id === 'steer').map(([id, label, Icon]) =>
          <button key={id} type="button" aria-pressed={kind === id} disabled={send.isPending} onClick={() => {
            if (id === 'steer') setSession(sessions.find(agent => agent.id === target)?.steering ?? '');
            setKind(id);
          }}><Icon />{label}</button>)}
      </div>
      <span className="hint">{hints[kind]}</span>
    </div>}
    {reply && <blockquote>{reply.body}</blockquote>}
    <div className="fields">
      {direct && !to && <label>Recipient
        <select required disabled={send.isPending} value={target} onChange={event => setTarget(event.target.value)}>
          <option value="">{targets.length ? 'Choose an agent' : 'Enroll an external agent first'}</option>
          {targets.map(agent => <option value={agent.id} key={agent.id}>{agent.session_name ?? agent.name}{agent.online ? '' : ' (offline)'}</option>)}
        </select>
      </label>}
      {steering ? <label>Live agent session
        <select required disabled={send.isPending || !sessions.length} value={selected ? session : ''}
          onChange={event => setSession(event.target.value)}>
          <option value="">{sessions.length ? 'Choose a session' : 'No connected session supports steering'}</option>
          {sessions.map(agent => <option value={agent.steering} key={agent.steering}>{agent.session_name ?? agent.name}</option>)}
        </select>
      </label> : <label>Topic
        <input placeholder="e.g. build.completed" required maxLength={128} value={topic} spellCheck={false}
          disabled={send.isPending || !!reply} onChange={event => setTopic(event.target.value)} />
      </label>}
    </div>
    {steering && !sessions.length && <span className="hint">Connect an agent that supports steering to this thread. After upgrading, restart the agent.</span>}
    <textarea data-focus aria-label="Message" rows={to ? 5 : 3} required maxLength={16384} value={body}
      disabled={send.isPending} placeholder={steering ? 'What should this session do now?' : reply ? 'Write a direct reply…' : kind === 'request' ? 'Describe the work to claim…' : 'Write a message…'}
      onChange={event => setBody(event.target.value)}
      onKeyDown={event => {
        if ((event.metaKey || event.ctrlKey) && event.key === 'Enter' && !event.nativeEvent.isComposing) {
          event.preventDefault();
          event.currentTarget.form?.requestSubmit();
        }
      }} />
    {invalid ? <p className="warning" role="alert">{invalid}</p>
      : automatic && <p className="hint">The local assistant will queue this shared request and reply to your inbox for $0 and one budget action.</p>}
    <Failure error={send.error} />
    <div className="row between">
      <span className="hint">{reply ? hints.direct : 'Ctrl / ⌘ + Enter'}</span>
      <button className="primary" disabled={blocked || send.isPending}>
        <Send />{send.isPending ? 'Sending…' : steering ? 'Steer session' : reply ? 'Send reply' : kind === 'event' ? 'Publish event' : kind === 'request' ? 'Post request' : 'Send direct'}
      </button>
    </div>
  </form>;
}
