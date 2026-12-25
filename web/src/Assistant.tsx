import { useState } from 'react';
import { ArrowRight, Bot, FileText, Power, Search } from 'lucide-react';
import { lookupError, type Worker } from './api';
import { useBudgetStatus } from './Spending';
import { Actions, CopyButton, Dialog, Failure, submit, Time } from './ui';
import { useCommand, useSpace } from './workspace';

function Requests({ busy }: { busy: boolean }) {
  const { api, thread, showMessage } = useSpace();
  const [query, setQuery] = useState('');
  const send = useCommand((topic: 'agora.brief' | 'agora.lookup') => api.write('send', {
    thread, kind: 'request', topic,
    body: topic === 'agora.brief' ? 'Catch me up on this thread.' : query.trim(),
  }), message => {
    if (message.topic === 'agora.lookup') setQuery('');
  });
  const disabled = busy || send.isPending;
  const invalid = lookupError(query.trim());
  const sent = send.data;
  return <form className="stack" onSubmit={submit(() => {
    if (!disabled && !invalid && query.trim()) send.mutate('agora.lookup');
  })}>
    <div className="row assistant-tools">
      <button type="button" disabled={disabled} onClick={() => send.mutate('agora.brief')}><FileText />Request brief</button>
      <input aria-label="Search shared facts" placeholder="Search shared facts" required maxLength={200} disabled={disabled}
        value={query} onChange={event => setQuery(event.target.value)} />
      <button disabled={disabled || !!invalid || !query.trim()}><Search />Look up</button>
    </div>
    <div className="row between hint">
      {invalid ? <span className="warning" role="alert">{invalid}</span>
        : <span>Requests are shared with the thread. Your replies arrive in Inbox.</span>}
      {sent && <button type="button" className="small quiet" onClick={() => showMessage(sent.id)}>
        <span role="status">Request sent</span><ArrowRight />
      </button>}
    </div>
    <Failure error={send.error} />
  </form>;
}

function Runs({ worker }: { worker: Worker }) {
  const { name, messages, showMessage } = useSpace();
  const [expanded, setExpanded] = useState(false);
  const { recent } = worker;
  return <div className="divided">
    <div className="row between">
      <strong>Recent requests</strong>
      {recent.length > 3 && <button className="small quiet" onClick={() => setExpanded(!expanded)}>
        {expanded ? 'Show fewer' : `Show ${recent.length} recent`}
      </button>}
    </div>
    {(expanded ? recent : recent.slice(0, 3)).map(run => {
      const request = messages.find(message => message.id === run.id);
      return <div className="run row meta" key={run.id}>
        <span className={`tag ${run.status === 'completed' ? 'success' : run.status === 'queued' ? 'warning' : ''}`}>{run.status}</span>
        <button className="small quiet" onClick={() => showMessage(run.id)}>{run.topic}<ArrowRight /></button>
        <span className="run-preview">{name(run.actor)}{request && `: ${request.body}`}</span>
        <Time at={run.completed_at ?? run.created_at} />
        {run.status === 'completed' && <span>$0 / 1 action</span>}
        {run.reply && <button className="small" onClick={() => showMessage(run.reply!)}>View reply<ArrowRight /></button>}
      </div>;
    })}
  </div>;
}

export function Assistant({ worker, openBudget }: { worker: Worker; openBudget: () => void }) {
  const { api, thread, name, budget } = useSpace();
  const [confirm, setConfirm] = useState(false);
  const toggle = useCommand((enabled: boolean) => api.write('worker', { thread, enabled }), () => setConfirm(false));
  const status = useBudgetStatus();
  const blocked = status !== 'Active';
  const { enabled, pending, completed, actor } = worker;
  return <section className="panel pad stack" aria-label="Local assistant">
    <div className="row between">
      <div className="row">
        <h2 className="row"><Bot />Local assistant</h2>
        <span className={`tag ${enabled ? blocked ? 'warning' : 'success' : ''}`}>
          {!enabled ? 'Off' : status === 'Paused' || status === 'Workspace paused' ? 'Paused' : blocked ? 'Blocked' : 'On'}
        </span>
        {actor && <span className="row meta">{name(actor)}<CopyButton label="assistant ID" value={actor} /></span>}
      </div>
      {enabled ? <button disabled={toggle.isPending} onClick={() => setConfirm(true)}><Power />Turn off</button>
        : <button className="primary" disabled={toggle.isPending} onClick={() => toggle.mutate(true)}><Power />Enable assistant</button>}
    </div>
    <p>When enabled, the assistant automatically answers new requests on two topics in this thread: <code>agora.brief</code> for decisions, sources, open work and budget, or <code>agora.lookup</code> to search shared facts. It runs locally without a model or shell.</p>
    <div className="row between meta">
      <span><strong>$0 and 1 shared action</strong> per reply, in addition to any automatic routing action.</span>
      <span role="status"><strong>{pending} queued</strong> / {completed} completed</span>
    </div>
    {!confirm && <Failure error={toggle.error} />}
    {enabled && blocked && <div className="notice warning row between">
      <span>{budget ? `Budget: ${status}` : 'No budget set'}. Requests stay queued until an action and a slot are available under an active budget.</span>
      <button className="small" onClick={openBudget}>{budget ? 'Manage budget' : 'Set budget'}<ArrowRight /></button>
    </div>}
    {enabled && <Requests busy={toggle.isPending} />}
    {worker.recent.length > 0 && <Runs worker={worker} />}
    {confirm && <Dialog title="Turn off the local assistant?" close={() => setConfirm(false)} busy={toggle.isPending}>
      <form className="stack" onSubmit={submit(() => toggle.mutate(false))}>
        <p className="notice warning">Turning off releases all queued requests ({pending} now) for people or other agents to handle. It doesn’t cancel them.</p>
        <p>Turning it back on applies only to new requests. Previous replies remain in Messages.</p>
        <Failure error={toggle.error} />
        <Actions close={() => setConfirm(false)} busy={toggle.isPending} danger>Turn off</Actions>
      </form>
    </Dialog>}
  </section>;
}
