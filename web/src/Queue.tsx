import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ArrowRight, ListChecks, MessageSquare, RefreshCw, X } from 'lucide-react';
import type { QueueItem, QueueState } from './api';
import { useBudgetStatus } from './Spending';
import { CopyButton, Empty, Failure, Header, Time } from './ui';
import { useSpace } from './workspace';

const labels = {
  uncertain: 'Review', unmatched: 'Unmatched', offline: 'Offline',
  ready: 'Ready', claimed: 'Claimed', local: 'Local',
} satisfies Record<QueueState, string>;
const states = Object.keys(labels) as QueueState[];
type Open = (page: 'Agents' | 'Budget') => void;

function Assignment({ item, open, budget }: { item: QueueItem; open: Open; budget: string }) {
  const { name } = useSpace();
  switch (item.state) {
    case 'uncertain': return <span className="warning">{name(item.claimed_by!)} lost the lease. Verify the outcome before requeuing.</span>;
    case 'unmatched': return <><span>Nobody else subscribes to this topic.</span><button className="small" onClick={() => open('Agents')}>Connect agent<ArrowRight /></button></>;
    case 'offline': return <><span>{item.subscribers} subscribed, none online</span><button className="small" onClick={() => open('Agents')}>See agents<ArrowRight /></button></>;
    case 'local': return budget === 'Active' ? <span>Queued for the local assistant</span> : <button className="small warning" onClick={() => open('Budget')}>{budget}<ArrowRight /></button>;
    case 'ready': return <span>{item.online} of {item.subscribers} eligible agents online</span>;
    case 'claimed': return <span>Held by <strong>{name(item.claimed_by!)}</strong>, attempt {item.attempt}</span>;
  }
}

export function Queue({ open }: { open: Open }) {
  const { thread, api, name, showMessage } = useSpace();
  const budget = useBudgetStatus();
  const [state, setState] = useState<QueueState>();
  const [topic, setTopic] = useState<string>();
  const [after, setAfter] = useState<string>();
  const page = useQuery({
    queryKey: ['thread', thread, 'queue', state, topic, after],
    queryFn: ({ signal }) => api.read('queue', { thread, state, topic, after }, signal),
  });
  const { data } = page;
  const total = data && Object.values(data.counts).reduce((a, b) => a + b, 0);
  function filter(next?: QueueState) {
    setState(next);
    setAfter(undefined);
  }
  return <>
    <Header title="Work queue">
      <button disabled={page.isFetching} onClick={() => page.refetch()}><RefreshCw />Refresh</button>
    </Header>
    <div className="row between">
      <p>Outstanding requests, oldest first. An online agent still needs to claim the work.</p>
      {topic && <button className="small message-link" onClick={() => { setTopic(undefined); setAfter(undefined); }}>{topic}<X /></button>}
    </div>
    <div className="queue-filters" aria-label="Filter work">
      <button aria-pressed={!state} onClick={() => filter()}>All<strong>{total ?? '…'}</strong></button>
      {states.map(value => <button key={value} aria-pressed={state === value} onClick={() => filter(value)}>
        {labels[value]}<strong>{data?.counts[value] ?? '…'}</strong>
      </button>)}
    </div>
    <Failure error={page.error} retry={() => page.refetch()} />
    {page.isPending && <p role="status">Checking requests…</p>}
    {data && (data.requests.length ? <section className="panel divided" aria-label="Outstanding requests">
      {data.requests.map(item => <article key={item.id} className="queue-item pad">
        <div className="row"><span className={`tag ${item.state === 'ready' ? 'success' : item.state === 'claimed' ? 'event' : 'warning'}`}>{labels[item.state]}</span></div>
        <div className="stack">
          <div className="row meta">
            <button title="Filter by this topic" className="small message-link" onClick={() => { setTopic(item.topic); setAfter(undefined); }}>{item.topic}</button>
            <span>By {name(item.actor)}</span><Time at={item.created_at} />
          </div>
          <div className="prose">{item.preview}</div>
          <div className="row meta"><Assignment item={item} open={open} budget={budget} /></div>
        </div>
        <div className="row">
          <button className="small" onClick={() => showMessage(item.id)}><MessageSquare />{item.state === 'uncertain' ? 'Review claim' : 'Conversation'}</button>
          <CopyButton label="request ID" value={item.id} />
        </div>
      </article>)}
    </section> : <Empty icon={ListChecks} title={after ? 'No more outstanding requests' : state || topic ? 'No matching requests' : 'Queue clear'} />)}
    <div className="row between">
      {after && <button onClick={() => setAfter(undefined)}>First page</button>}
      {data?.more && <button onClick={() => setAfter(data.requests.at(-1)!.id)}>Next requests<ArrowRight /></button>}
    </div>
  </>;
}
