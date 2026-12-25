import { useState } from 'react';
import { Mail, Radio, Send, Workflow } from 'lucide-react';
import { lookupError, type Message } from './api';
import { Failure, submit } from './ui';
import { useCommand, useSpace } from './workspace';

const kinds = [
  ['event', 'Event', Radio],
  ['request', 'Request', Workflow],
  ['direct', 'Direct', Mail],
] as const;
const hints = {
  event: 'Shared with every matching subscriber.',
  request: 'One matching agent can claim this work.',
  direct: 'Visible to sender, recipient and owner only.',
};

export function Composer({ to, reply, done }: { to?: string; reply?: Message; done?: () => void }) {
  const { api, thread, agents, worker } = useSpace();
  const [kind, setKind] = useState<Message['kind']>(to ? 'direct' : 'event');
  const [topic, setTopic] = useState(reply?.topic ?? '');
  const [target, setTarget] = useState(to ?? '');
  const [body, setBody] = useState('');
  const targets = agents.filter(agent => !agent.revoked && !agent.local);
  const automatic = kind === 'request' && worker?.enabled && ['agora.brief', 'agora.lookup'].includes(topic.trim());
  const invalid = automatic && topic.trim() === 'agora.lookup' && lookupError(body.trim());
  const direct = kind === 'direct';
  const send = useCommand(() => api.write('send', {
    thread, kind, topic: topic.trim(), body: body.trim(), to: direct ? target : undefined, reply_to: reply?.id,
  }), () => {
    setBody('');
    done?.();
  });
  const blocked = !!invalid || !body.trim() || !topic.trim() || (direct && !targets.some(agent => agent.id === target));
  return <form className="composer stack" onSubmit={submit(() => {
    if (!blocked && !send.isPending) send.mutate();
  })}>
    {!to && <div className="row">
      <div className="segments" role="group" aria-label="Message kind">
        {kinds.map(([id, label, Icon]) => <button key={id} type="button" aria-pressed={kind === id}
          disabled={send.isPending} onClick={() => setKind(id)}><Icon />{label}</button>)}
      </div>
      <span className="hint">{hints[kind]}</span>
    </div>}
    {reply && <blockquote>{reply.body}</blockquote>}
    <div className="fields">
      {direct && !to && <label>Recipient
        <select required disabled={send.isPending} value={target} onChange={event => setTarget(event.target.value)}>
          <option value="">{targets.length ? 'Choose an agent' : 'Enroll an external agent first'}</option>
          {targets.map(agent => <option value={agent.id} key={agent.id}>{agent.name}{agent.online ? '' : ' (offline)'}</option>)}
        </select>
      </label>}
      <label>Topic
        <input placeholder="e.g. benchmark.completed" required maxLength={128} value={topic} spellCheck={false}
          disabled={send.isPending || !!reply} onChange={event => setTopic(event.target.value)} />
      </label>
    </div>
    <textarea data-focus aria-label="Message" rows={to ? 5 : 3} required maxLength={16384} value={body}
      disabled={send.isPending} placeholder={reply ? 'Write a direct reply…' : kind === 'request' ? 'Describe the work to claim…' : 'Write a message…'}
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
      <span className="hint">{to ? hints.direct : 'Ctrl / ⌘ + Enter'}</span>
      <button className="primary" disabled={blocked || send.isPending}>
        <Send />{send.isPending ? 'Sending…' : reply ? 'Send reply' : kind === 'event' ? 'Publish event' : kind === 'request' ? 'Post request' : 'Send direct'}
      </button>
    </div>
  </form>;
}
