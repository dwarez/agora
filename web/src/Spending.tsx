import { useEffect, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ArrowRight, CirclePause, CirclePlay, ListChecks, Pencil, Plus, Route, ShieldAlert, Wallet } from 'lucide-react';
import type { Budget, Charge, Rule } from './api';
import { Actions, CopyButton, Dialog, Empty, Failure, Header, submit, Time } from './ui';
import { useCommand, useSpace } from './workspace';

export function dollars(micros: number) {
  const whole = Math.floor(micros / 1_000_000);
  const fraction = String(micros % 1_000_000).padStart(6, '0').replace(/0+$/, '').padEnd(2, '0');
  return `${whole}.${fraction}`;
}

function micros(value: string) {
  const match = /^(\d+)(?:\.(\d{1,6}))?$/.exec(value.trim());
  if (!match) throw new Error('Enter a USD amount with up to six decimal places, like 0.000125.');
  const amount = Number(match[1] + (match[2] ?? '').padEnd(6, '0'));
  if (!Number.isSafeInteger(amount)) throw new Error('Amount exceeds the supported range.');
  return amount;
}

export function useBudgetStatus(scope: 'effective' | 'workspace' | 'thread' = 'effective') {
  const { budget, charges, workspace } = useSpace();
  const cap = workspace.budget;
  const [now, setNow] = useState(Date.now);
  const expiry = Math.min(
    cap && cap.expires_at > now ? cap.expires_at : Infinity,
    budget && budget.expires_at > now ? budget.expires_at : Infinity,
  );
  useEffect(() => {
    if (!Number.isFinite(expiry)) return;
    const timer = window.setTimeout(() => setNow(Date.now()), Math.min(expiry - Date.now(), 2_147_483_647));
    return () => clearTimeout(timer);
  }, [expiry, now]);
  if (scope !== 'thread') {
    if (workspace.paused) return 'Workspace paused';
    if (cap) {
      if (cap.expires_at <= Date.now()) return 'Workspace expired';
      if (cap.actions >= cap.max_actions) return 'Workspace action limit reached';
      if (workspace.active === cap.max_parallel) return 'Workspace slots in use';
    }
    if (scope === 'workspace') return 'Active';
  }
  if (!budget) return 'Not configured';
  if (budget.paused) return 'Paused';
  if (budget.expires_at <= Date.now()) return 'Expired';
  if (budget.actions >= budget.max_actions) return 'Action limit reached';
  let slots = budget.max_parallel;
  for (const charge of charges) {
    if (charge.status !== 'settled' && --slots === 0) return 'All slots in use';
  }
  return 'Active';
}

function Summary({ budget, global = false }: { budget: Budget; global?: boolean }) {
  const total = budget.spent_micros + budget.reserved_micros;
  const status = useBudgetStatus(global ? 'workspace' : 'thread');
  return <>
    <div className="row between">
      <span className={`tag ${status === 'Active' ? 'success' : 'warning'}`}>{!global && status === 'Active' ? 'Thread active' : status}</span>
      <span className="meta">{budget.expires_at <= Date.now() ? 'Expired' : 'Expires'} <Time at={budget.expires_at} /></span>
    </div>
    <div className="balance">
      <strong>${dollars(budget.limit_micros - total)}</strong> remaining of ${dollars(budget.limit_micros)}
      <progress aria-label="Spent or reserved" value={total} max={budget.limit_micros || 1} />
    </div>
    <div className="row between meta">
      <span>${dollars(budget.spent_micros)} spent</span><span>${dollars(budget.reserved_micros)} reserved</span>
    </div>
    <div className="row between meta">
      <span>{budget.actions} / {budget.max_actions} actions</span><span>{budget.max_parallel} parallel</span>
    </div>
  </>;
}

export function BudgetCard({ open }: { open: () => void }) {
  const { budget, charges } = useSpace();
  const uncertain = charges.filter(charge => charge.status === 'uncertain').length;
  return <section className="panel pad stack">
    <div className="row between">
      <h2 className="row"><Wallet />Budget</h2>
      <button className="small quiet" onClick={open}>{budget ? 'Manage' : 'Set limits'}<ArrowRight /></button>
    </div>
    {budget ? <Summary budget={budget} /> : <p>No budget. Routing, assistant runs and new reservations are blocked.</p>}
    {uncertain > 0 && <button className="warning" onClick={open}><ShieldAlert />Review {uncertain} uncertain</button>}
    <p className="hint">External sessions are not capped by Agora.</p>
  </section>;
}

function localDate(ms: number) {
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return '';
  return new Date(ms - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}

function Limits({ close, global }: { close: () => void; global: boolean }) {
  const { thread, api, workspace, budget: local } = useSpace();
  const [budget] = useState(global ? workspace.budget : local);
  const [expected] = useState(global ? workspace.revision : local?.revision ?? 0);
  const [limit, setLimit] = useState(dollars(budget?.limit_micros ?? 0));
  const [actions, setActions] = useState(String(budget?.max_actions ?? 1));
  const [parallel, setParallel] = useState(String(budget?.max_parallel ?? 1));
  const [expires, setExpires] = useState(budget ? localDate(budget.expires_at) : '');
  const save = useCommand(async () => {
    const expires_at = budget && localDate(budget.expires_at) === expires ? budget.expires_at : new Date(expires).getTime();
    if (!Number.isSafeInteger(expires_at) || expires_at <= Date.now()) throw new Error('Choose a future expiry in local time.');
    const limits = { expected, limit_micros: micros(limit), expires_at, max_actions: Number(actions), max_parallel: Number(parallel) };
    if (global) await api.write('workspace_budget', limits);
    else await api.write('budget', { thread, ...limits });
  }, close);
  return <Dialog title={global ? 'Workspace limits' : budget ? 'Edit budget' : 'Set budget'} close={close} busy={save.isPending}>
    <form className="stack" onSubmit={submit(save.mutate)}>
      {global && <p className="notice">Applies to all current and future threads together, including past usage. Every thread still needs its own budget. Once set, this ceiling can be edited but not removed.</p>}
      <label>Total limit (USD)
        <input required inputMode="decimal" data-focus value={limit} onChange={event => setLimit(event.target.value)} />
      </label>
      <div className="fields">
        <label>Maximum actions
          <input required type="number" min="1" max={Number.MAX_SAFE_INTEGER} value={actions} onChange={event => setActions(event.target.value)} />
        </label>
        <label>Parallel slots
          <input required type="number" min="1" max={Number.MAX_SAFE_INTEGER} value={parallel} onChange={event => setParallel(event.target.value)} />
        </label>
      </div>
      <label>Expires (local time)
        <input required type="datetime-local" value={expires} onChange={event => setExpires(event.target.value)} />
      </label>
      <p>Each reservation, automatic route or assistant reply uses one action. Unsettled reservations occupy a parallel slot. Saving limits preserves activity and pause state.</p>
      <p className="notice">Routing and queued assistant requests can run even at $0. These limits do not control external tools or model sessions.</p>
      <Failure error={save.error} />
      <Actions close={close} busy={save.isPending}>Save limits</Actions>
    </form>
  </Dialog>;
}

function Resume({ revision, global = false, close }: { revision: number; global?: boolean; close: () => void }) {
  const { api, thread } = useSpace();
  const [expected] = useState(revision);
  const resume = useCommand(async () => {
    if (global) await api.write('resume_all', { expected });
    else await api.write('resume', { thread, expected });
  }, close);
  return <Dialog title={global ? 'Resume workspace?' : 'Resume budget?'} close={close} busy={resume.isPending}>
    <form className="stack" onSubmit={submit(resume.mutate)}>
      <p>{global
        ? 'Every unpaused thread can admit new reservations, route events and process queued assistant requests within its limits. Paused threads stay paused.'
        : 'Queued assistant requests, new reservations and automatic routing can run again within the remaining limits. Expiry and usage are unchanged.'}</p>
      <Failure error={resume.error} />
      <Actions close={close} busy={resume.isPending}>{global ? 'Resume workspace' : 'Resume'}</Actions>
    </form>
  </Dialog>;
}

function Toggle({ budget }: { budget: Budget }) {
  const { api, thread } = useSpace();
  const [confirm, setConfirm] = useState(false);
  const pause = useCommand(() => api.write('pause', { thread }));
  return <>
    {budget.paused ? <button onClick={() => setConfirm(true)}><CirclePlay />Resume</button>
      : <button className="warning" disabled={pause.isPending} onClick={() => pause.mutate()}><CirclePause />Pause</button>}
    <Failure error={pause.error} />
    {confirm && <Resume revision={budget.revision} close={() => setConfirm(false)} />}
  </>;
}

export function WorkspaceGuard({ manage }: { manage: () => void }) {
  const { api, workspace } = useSpace();
  const [confirm, setConfirm] = useState(false);
  const pause = useCommand(() => api.write('pause_all', {}));
  const status = useBudgetStatus('workspace');
  const cap = workspace.budget;
  return <div className="stack">
    <div className="row between meta">
      <button className="small quiet" onClick={manage}>
        <Wallet />Workspace{cap ? `: $${dollars(cap.limit_micros - cap.spent_micros - cap.reserved_micros)} left` : ': no shared limit'}<ArrowRight />
      </button>
      {status !== 'Active' && <strong role="status" className="warning">{status}</strong>}
      {cap && <span>{cap.actions}/{cap.max_actions} actions across all threads</span>}
      {workspace.paused ? <button className="small" onClick={() => setConfirm(true)}><CirclePlay />Resume workspace</button>
        : <button className="small warning" disabled={pause.isPending} onClick={() => pause.mutate()}><CirclePause />Pause all budgets</button>}
    </div>
    <Failure error={pause.error} />
    {confirm && <Resume revision={workspace.revision} global close={() => setConfirm(false)} />}
  </div>;
}

function Entry({ charge, close }: { charge?: Charge; close: () => void }) {
  const { api, thread } = useSpace();
  const [amount, setAmount] = useState('');
  const [label, setLabel] = useState('');
  const save = useCommand(async () => {
    const value = micros(amount);
    if (charge) {
      if (value > charge.amount_micros) throw new Error('Actual amount cannot exceed the reservation.');
      return api.write('settle', { thread, id: charge.id, actual_micros: value });
    }
    return api.write('reserve', { thread, label: label.trim(), amount_micros: value });
  }, close);
  return <Dialog title={charge ? 'Settle reservation' : 'Reserve funds'} close={close} busy={save.isPending}>
    <form className="stack" onSubmit={submit(save.mutate)}>
      {charge ? <>
        <strong>{charge.label}</strong>
        <p>Verify the actual cost before settling. Enter 0 only if no cost was incurred. The unused portion of ${dollars(charge.amount_micros)} will be released.</p>
      </> : <>
        <label>Purpose
          <input required data-focus maxLength={256} value={label} onChange={event => setLabel(event.target.value)} />
        </label>
        <p>This records a hold and uses an action. It doesn’t call a provider or start work.</p>
      </>}
      <label>{charge ? 'Verified cost (USD)' : 'Reserve (USD)'}
        <input required data-focus inputMode="decimal" placeholder="0.00" value={amount} onChange={event => setAmount(event.target.value)} />
      </label>
      <Failure error={save.error} />
      <Actions close={close} busy={save.isPending}>{charge ? 'Settle reservation' : 'Reserve funds'}</Actions>
    </form>
  </Dialog>;
}

function Ledger() {
  const { budget, charges, name, workspace } = useSpace();
  const [edit, setEdit] = useState<'new' | Charge>();
  const status = useBudgetStatus();
  const cap = workspace.budget;
  const allow = budget && status === 'Active' &&
    budget.spent_micros + budget.reserved_micros < budget.limit_micros &&
    (!cap || cap.spent_micros + cap.reserved_micros < cap.limit_micros);
  return <>
    <div className="row between">
      <h2 className="row"><ListChecks />Reservations</h2>
      <button disabled={!allow} onClick={() => setEdit('new')}><Plus />Reserve funds</button>
    </div>
    {!charges.length ? <Empty icon={Wallet} title="No reservations">Holds and verified costs appear here.</Empty> : <>
      <p className="hint">All outstanding and recent settled entries. Verify uncertain costs after a service restart. Settling doesn’t restore actions.</p>
      <div className="panel divided">
        {charges.map(charge => <article key={charge.id} className="pad stack">
          <div className="row">
            <strong className="grow">{charge.label}</strong>
            <span className={`tag ${charge.status === 'uncertain' ? 'warning' : ''}`}>{charge.status}</span>
            <span>${dollars(charge.actual_micros ?? charge.amount_micros)}</span>
          </div>
          <div className="row meta">
            {name(charge.actor)} <Time at={charge.created_at} />
            <CopyButton label="reservation ID" value={charge.id} />
            <span className="grow" />
            {charge.status === 'settled' ? `Reserved $${dollars(charge.amount_micros)}`
              : <button className="small" onClick={() => setEdit(charge)}>Settle</button>}
          </div>
        </article>)}
      </div>
    </>}
    {edit && <Entry charge={edit === 'new' ? undefined : edit} close={() => setEdit(undefined)} />}
  </>;
}

function RuleEditor({ rule, close }: { rule?: Rule; close: () => void }) {
  const { api, thread } = useSpace();
  const [pattern, setPattern] = useState(rule?.pattern ?? '');
  const [topic, setTopic] = useState(rule?.topic ?? '');
  const save = useCommand(() => api.write('rule', { thread, pattern: pattern.trim(), topic: topic.trim() }), close);
  return <Dialog title="Event routing rule" close={close} busy={save.isPending}>
    <form className="stack" onSubmit={submit(save.mutate)}>
      <label>Match events
        <input required data-focus spellCheck={false} placeholder="benchmark.*" value={pattern} maxLength={128} onChange={event => setPattern(event.target.value)} />
      </label>
      <label>Request topic
        <input required spellCheck={false} placeholder="review.result" value={topic} maxLength={128} onChange={event => setTopic(event.target.value)} />
      </label>
      <p>Use <code>*</code> for one segment or <code>#</code> for zero or more in the event pattern. Use a literal topic for requests.</p>
      <p className="notice">Matching events copy their body and author to a queued request. Each match needs an available slot and consumes one action when routed, even at $0. No model is started.</p>
      <Failure error={save.error} />
      <Actions close={close} busy={save.isPending}>{rule ? 'Replace rule' : 'Enable rule'}</Actions>
    </form>
  </Dialog>;
}

function Routing() {
  const { api, thread } = useSpace();
  const [show, setShow] = useState(false);
  const rules = useQuery({
    queryKey: ['thread', thread, 'rules'],
    queryFn: ({ signal }) => api.read('rules', { thread }, signal),
  });
  const rule = rules.data?.rules[0];
  const disable = useCommand(() => api.write('rule', { thread, pattern: '', topic: '' }));
  return <section className="panel pad stack">
    <h2 className="row"><Route />Automatic routing</h2>
    <Failure error={rules.error} retry={() => rules.refetch()} />
    <Failure error={disable.error} />
    {rules.isPending && <p role="status">Checking rule…</p>}
    {rules.data && (rule ? <>
      <div className="row"><code>{rule.pattern}</code><ArrowRight /><code>{rule.topic}</code></div>
      <p>Matching events can queue a request within the action and parallel limits, even with no USD remaining.</p>
      <div className="row">
        <button onClick={() => setShow(true)}><Pencil />Edit rule</button>
        <button className="danger" disabled={disable.isPending} onClick={() => disable.mutate()}>Disable</button>
      </div>
    </> : <>
      <p>No rule configured. Convert matching events into requests under an active budget.</p>
      <button onClick={() => setShow(true)}><Plus />Add rule</button>
    </>)}
    {show && <RuleEditor rule={rule} close={() => setShow(false)} />}
  </section>;
}

export function Spending() {
  const { budget, workspace } = useSpace();
  const [edit, setEdit] = useState<'thread' | 'workspace'>();
  return <>
    <Header title="Thread budget">
      <div className="row">
        {budget && <Toggle budget={budget} />}
        <button className="primary" onClick={() => setEdit('thread')}><Pencil />{budget ? 'Edit limits' : 'Set budget'}</button>
      </div>
    </Header>
    <p>Pausing blocks reservations, automatic routing and local assistant runs. Requests stay queued. It doesn’t stop external tools, model calls or running sessions.</p>
    <div className="split">
      <div className="stack">
        <section className="panel pad stack">
          {budget ? <Summary budget={budget} /> : <>
            <h2>No budget configured</h2>
            <p>Set limits and an expiry to allow reservations, automatic routing and local assistant runs. A $0 limit permits routing and assistant replies only.</p>
          </>}
        </section>
        <Ledger />
      </div>
      <aside className="stack">
        <section className="panel pad stack">
          <h2>All threads combined</h2>
          {workspace.budget ? <Summary budget={workspace.budget} global /> : <p>No workspace ceiling. Only individual thread limits apply unless you pause all budgets.</p>}
          <button onClick={() => setEdit('workspace')}><Pencil />{workspace.budget ? 'Edit workspace limits' : 'Set workspace limits'}</button>
        </section>
        <Routing />
      </aside>
    </div>
    {edit && <Limits global={edit === 'workspace'} close={() => setEdit(undefined)} />}
  </>;
}
