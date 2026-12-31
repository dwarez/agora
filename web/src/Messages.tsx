import { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ArrowRight, BookOpen, CheckCheck, Inbox, Mail, MessageSquare, Navigation, Radio, Reply, ShieldAlert, Workflow } from 'lucide-react';
import type { Message } from './api';
import { Roster } from './Agents';
import { Composer } from './Composer';
import { WorkTrail } from './WorkTrail';
import { useMessageFact } from './Knowledge';
import { BudgetCard } from './Spending';
import { Actions, CopyButton, Dialog, Empty, Failure, Header, More, submit, Time } from './ui';
import { useCommand, usePages, useSpace } from './workspace';

const icons = { event: Radio, request: Workflow, direct: Mail, steer: Navigation };
const status = { published: 'Published', acked: 'Acknowledged', uncertain: 'Uncertain', open: 'Open', claimed: 'Claimed', withdrawn: 'Withdrawn', expired: 'Session ended before pickup' };

function Withdraw({ message, close }: { message: Message; close: () => void }) {
  const { thread, api } = useSpace();
  const [reason, setReason] = useState('');
  const withdraw = useCommand(() => api.write('withdraw', {
    thread, id: message.id, attempt: message.attempt, reason: reason.trim(),
  }), close);
  return <Dialog title="Withdraw open request?" close={close} busy={withdraw.isPending}>
    <blockquote>{message.body}</blockquote>
    <p>Remove this request from the queue. This does not cancel external work, refund actions or withdraw any linked requests.</p>
    <form className="stack" onSubmit={submit(() => { if (reason.trim()) withdraw.mutate(); })}>
      <label>Reason shared with this thread
        <textarea required data-focus maxLength={512} value={reason} onChange={event => setReason(event.target.value)} />
      </label>
      <Failure error={withdraw.error} />
      <Actions close={close} busy={withdraw.isPending} danger>Withdraw request</Actions>
    </form>
  </Dialog>;
}

function Recover({ message, close }: { message: Message; close: () => void }) {
  const { thread, api, name } = useSpace();
  const [action, setAction] = useState<'complete' | 'requeue'>();
  const resolve = useCommand(() => api.write('resolve', { thread, id: message.id, attempt: message.attempt, action: action! }), close);
  return <Dialog title="Resolve uncertain request" close={close} busy={resolve.isPending}>
    <blockquote>{message.body}</blockquote>
    <p>{message.claimed_by ? name(message.claimed_by) : 'The claimant'} disconnected during attempt {message.attempt}. Verify the outcome before you decide.</p>
    <form className="stack" onSubmit={submit(resolve.mutate)}>
      <label className="choice">
        <input type="radio" name="action" required onChange={() => setAction('complete')} />
        <span><strong>Mark complete</strong><br />Close the request without running it again.</span>
      </label>
      <label className="choice">
        <input type="radio" name="action" onChange={() => setAction('requeue')} />
        <span><strong>Requeue</strong><br />Allow another claim. This could repeat external work.</span>
      </label>
      <Failure error={resolve.error} />
      <Actions close={close} busy={resolve.isPending} danger={action === 'requeue'}>Resolve request</Actions>
    </form>
  </Dialog>;
}

function Feed({ items, empty, focused, review }: {
  items: Message[]; empty: string; focused?: string; review: (message: Message) => void;
}) {
  const { api, thread, me, agents, name, worker, messages, showMessage } = useSpace();
  const [reply, setReply] = useState<Message>();
  const [resolve, setResolve] = useState<Message>();
  const [withdraw, setWithdraw] = useState<Message>();
  const ack = useCommand((id: string) => api.write('ack', { thread, id }));
  const available = new Set(agents.filter(agent => !agent.revoked && !agent.local).map(agent => agent.id));
  const runs = new Map(worker?.recent.map(run => [run.id, run]));
  const byId = new Map(items.map(item => [item.id, item]));
  if (!items.length) return <Empty icon={MessageSquare} title={empty} />;
  return <section className="panel divided" aria-label="Message list">
    {items.map(item => {
      const Icon = icons[item.kind];
      const parent = item.reply_to ? byId.get(item.reply_to) ?? messages.find(m => m.id === item.reply_to) : undefined;
      const run = runs.get(item.id);
      const canReply = available.has(item.actor) && (!item.to || item.to === me.id);
      const canAck = item.to === me.id && item.status !== 'acked';
      const pending = item.kind === 'event' ? item.recipients.filter(id => !item.acks.includes(id)) : [];
      const state = item.kind === 'steer'
        ? item.status === 'acked' ? 'Picked up by agent' : item.status === 'open' ? 'Waiting for agent' : status[item.status]
        : item.status === 'acked' && !item.acks.length ? 'Completed' : status[item.status];
      return <article className="message pad stack" key={item.id}>
        <div className="row">
          <span className={`tag ${item.kind}`}><Icon />{item.kind}</span>
          <strong>{item.kind === 'steer' ? 'Private instruction' : item.topic}</strong>
          <span className="grow" />
          <Time at={item.created_at} />
        </div>
        <div className="row meta">
          <strong>{name(item.actor)}</strong>
          {item.to && <><ArrowRight /><strong>{name(item.to)}</strong></>}
          {item.reply_to && <div className="row">
            <button className="small quiet message-link" onClick={() => showMessage(item.reply_to!)}>
              <Reply />{parent ? `${name(parent.actor)}: ${parent.topic}` : `In reply to ${item.reply_to.slice(0, 8)}`}
            </button>
            <CopyButton label="parent ID" value={item.reply_to} />
          </div>}
        </div>
        {parent && parent.body !== item.body && <blockquote>{parent.body}</blockquote>}
        <div className="prose">{item.body}</div>
        {item.withdrawal && <blockquote>Withdrawn by owner: {item.withdrawal}</blockquote>}
        <div className="row meta">
          <span className={item.status === 'uncertain' ? 'warning' : item.status === 'acked' ? 'success' : ''}>{state}</span>
          {run?.status === 'queued' && <span className="warning">Queued for local assistant</span>}
          {run?.reply && <button className="small" onClick={() => showMessage(run.reply!)}><ArrowRight />View reply</button>}
          {item.claimed_by && item.status !== 'acked' && <span>Claim: {name(item.claimed_by)}, attempt {item.attempt}</span>}
          {item.kind === 'event' && !item.recipients.length && <span>No subscribers</span>}
          {pending.length > 0 && <span>Pending: {pending.map(name).join(', ')}</span>}
          {item.acks.length > 0 && <span className="row"><CheckCheck />{item.status === 'acked' ? 'by' : 'Acknowledged by'} {item.acks.map(name).join(', ')}</span>}
          {focused !== item.id && <button className="small quiet" onClick={() => showMessage(item.id)}><MessageSquare />Conversation</button>}
          <CopyButton label="message ID" value={item.id} />
          <div className="grow" />
          <button className="small quiet" onClick={() => review(item)}><BookOpen />Save to Knowledge</button>
          {canReply && <button className="small quiet" onClick={() => setReply(item)}><Reply />Reply</button>}
          {canAck && <button className="small" disabled={ack.isPending} onClick={() => ack.mutate(item.id)}>
            <CheckCheck />Acknowledge
          </button>}
          {item.status === 'uncertain' && <button className="small warning" onClick={() => setResolve(item)}><ShieldAlert />Resolve</button>}
          {item.kind === 'request' && item.status === 'open' && <button className="small quiet" onClick={() => setWithdraw(item)}>Withdraw</button>}
        </div>
        {ack.variables === item.id && <Failure error={ack.error} />}
      </article>;
    })}
    {reply && <Dialog title={`Reply to ${name(reply.actor)}`} close={() => setReply(undefined)}>
      <Composer to={reply.actor} reply={reply} done={() => setReply(undefined)} />
    </Dialog>}
    {resolve && <Recover message={resolve} close={() => setResolve(undefined)} />}
    {withdraw && <Withdraw message={withdraw} close={() => setWithdraw(undefined)} />}
  </section>;
}

function useHistory(archived: boolean, kind?: Message['kind'], query?: string) {
  const { api, thread, messages } = useSpace();
  return usePages<Message, string>(['history', archived, kind, query],
    async (before, signal) => (await api.read('history', { thread, before, kind, query, archived }, signal)).messages,
    page => page.length === 200 ? page[0].id : undefined,
    archived || kind || query ? undefined : messages,
  );
}

export function MessageDialog({ id, close }: { id: string; close: () => void }) {
  const { api, thread } = useSpace();
  const [before, setBefore] = useState<string>();
  const [trail, setTrail] = useState(false);
  const { data, error, refetch, isPending } = useQuery({
    enabled: !trail,
    queryKey: ['thread', thread, 'message', id, before],
    queryFn: ({ signal }) => api.read('message', { thread, id, before }, signal),
  });
  const { review, editor } = useMessageFact();
  return <>
    <Dialog title="Conversation" close={close} wide>
      <div className="segments" role="group" aria-label="Conversation view">
        <button aria-pressed={!trail} onClick={() => setTrail(false)}>Replies</button>
        <button aria-pressed={trail} onClick={() => setTrail(true)}>Work trail</button>
      </div>
      {trail ? <WorkTrail id={id} back={() => setTrail(false)} /> : <>
      <Failure error={error} retry={() => refetch()} />
      {isPending && <p role="status">Loading conversation…</p>}
      {data && <>
        <Feed items={[data.message]} focused={id} empty="Message unavailable" review={review} />
        <div className="row between">
          <h2>Replies and linked requests</h2>
          {before && <button className="small" onClick={() => setBefore(undefined)}>Newest replies</button>}
        </div>
        {data.replies.length ? <Feed items={data.replies} empty="No replies" review={review} /> : <p>No replies yet.</p>}
        {data.more && <button onClick={() => setBefore(data.replies.at(-1)!.id)}>Older replies</button>}
      </>}
      </>}
    </Dialog>
    {editor}
  </>;
}

function History({ archived = false }: { archived?: boolean }) {
  const { review, editor } = useMessageFact();
  const [filter, setFilter] = useState<Message['kind']>();
  const [input, setInput] = useState('');
  const [query, setQuery] = useState('');
  const history = useHistory(archived, filter, query || undefined);
  const items = useMemo(() => history.data?.pages.flatMap(page => page.toReversed()) ?? [], [history.data]);
  return <>
    {!archived && <>
      <h1 className="sr">Messages</h1>
      <section className="panel pad"><Composer /></section>
    </>}
    <div className="row between">
      <h2>{query ? `Messages matching “${query}”` : archived ? 'Acknowledged by you' : 'Recent messages'}</h2>
      {!archived && <select aria-label="Filter by kind" className="compact" value={filter ?? ''} onChange={event => setFilter((event.target.value || undefined) as Message['kind'] | undefined)}>
        <option value="">All kinds</option>
        <option value="event">Events</option>
        <option value="request">Requests</option>
        <option value="direct">Directs</option>
        <option value="steer">Steering</option>
      </select>}
    </div>
    <form className="row" onSubmit={submit(() => setQuery(input.trim()))}>
      <input className="grow message-query" type="search" aria-label={archived ? 'Search archived messages' : 'Search messages'}
        placeholder={archived ? 'Search archived topics and messages' : 'Search all topics and messages'} maxLength={200}
        value={input} onChange={event => setInput(event.target.value)} />
      <button>Search</button>
      {query && <button type="button" onClick={() => { setInput(''); setQuery(''); }}>Clear</button>}
    </form>
    <Failure error={history.error} retry={() => history.refetch()} />
    {history.isPending && <p role="status">Reading messages…</p>}
    {history.data && <Feed items={items} empty={filter || query ? 'No matching messages' : archived ? 'No archived messages yet' : 'No messages yet'} review={review} />}
    <More result={history} />
    {editor}
  </>;
}

type InboxProps = { loading: boolean; unavailable: boolean; more?: boolean };

function OwnerInbox({ archived, open, ...props }: InboxProps & {
  archived: boolean;
  open: (page: 'Inbox' | 'Archived') => void;
}) {
  return <>
    <Header title="Inbox">
      <div className="segments" role="group" aria-label="Inbox view">
        <button aria-pressed={!archived} onClick={() => open('Inbox')}>Pending</button>
        <button aria-pressed={archived} onClick={() => open('Archived')}>Archived</button>
      </div>
    </Header>
    {archived ? <History archived /> : <Pending {...props} />}
  </>;
}

function Pending({ loading, unavailable, more }: InboxProps) {
  const { inbox, uncertain, api, thread } = useSpace();
  const { review, editor } = useMessageFact();
  const [after, setAfter] = useState<string>();
  const page = useQuery({
    queryKey: ['thread', thread, 'inbox', after],
    queryFn: ({ signal }) => api.read('inbox', { thread, after }, signal),
    enabled: !!after,
  });
  const items = after ? page.data?.messages ?? [] : inbox;
  return <>
    {uncertain.length > 0 && <>
      <h2 className="warning row"><ShieldAlert />Uncertain requests</h2>
      <Feed items={uncertain} empty="No uncertain requests" review={review} />
    </>}
    <h2>Awaiting your acknowledgment</h2>
    {after && <div className="row"><button onClick={() => setAfter(undefined)}>First page</button></div>}
    <Failure error={page.error} retry={() => page.refetch()} />
    {(after ? page.isPending : loading) ? <p role="status">Checking inbox…</p> : items.length ? <>
      <p>Replying keeps a message here. Acknowledge it to move it to Archived.</p>
      <Feed items={items} empty="No more messages" review={review} />
      {(after ? page.data?.more : more) && <button onClick={() => setAfter(items.at(-1)!.id)}>Next deliveries<ArrowRight /></button>}
    </> : !unavailable && !page.error && <Empty icon={Inbox} title={after ? 'No more messages' : 'Inbox clear'}>Find messages you acknowledged in Archived.</Empty>}
    {editor}
  </>;
}

export function Messages({ view, open, ...props }: InboxProps & {
  view: 'Messages' | 'Inbox' | 'Archived';
  open: (page: 'Inbox' | 'Archived' | 'Agents' | 'Budget') => void;
}) {
  const { uncertain } = useSpace();
  const isInbox = view !== 'Messages';
  return <div className="split">
    <div className="stack">
      {!isInbox && uncertain.length > 0 && <button className="notice warning" onClick={() => open('Inbox')}>
        <ShieldAlert />Review uncertain requests ({uncertain.length})<ArrowRight />
      </button>}
      {isInbox ? <OwnerInbox archived={view === 'Archived'} open={open} {...props} /> : <History />}
    </div>
    <aside className="stack">
      <Roster open={() => open('Agents')} />
      <BudgetCard open={() => open('Budget')} />
    </aside>
  </div>;
}
