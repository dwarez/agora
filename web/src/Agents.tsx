import { useMemo, useState } from 'react';
import { ArrowRight, Ban, Bot, Mail, Pencil, Terminal, UserPlus, Users } from 'lucide-react';
import { Assistant } from './Assistant';
import { serviceUrl, type Agent, type Enrollment } from './api';
import { Composer } from './Composer';
import { Actions, CopyButton, Dialog, Empty, Failure, Header, submit, Time } from './ui';
import { useCommand, useSpace } from './workspace';

export function UnassignedAgents({ labels }: { labels: string[] }) {
  return <section className="row meta presence" aria-label="Unassigned agent sessions">
    <Terminal /><strong>Unassigned agents</strong>
    <span>{labels.join(', ')}</span>
    <span>Private. No conversation shared. Run <code>/agora</code> in the session to join a thread.</span>
  </section>;
}

function ConnectAgent({ close }: { close: () => void }) {
  const { thread, agents } = useSpace();
  const [harness, setHarness] = useState('omp');
  const taken = useMemo(() => new Set(agents.map(agent => agent.name.toLowerCase())), [agents]);
  const [name, setName] = useState(() => {
    let candidate = 'reviewer';
    for (let n = 2; taken.has(candidate); n++) candidate = `reviewer-${n}`;
    return candidate;
  });
  const [topic, setTopic] = useState('review.#');
  const [assist, setAssist] = useState(false);
  const error = !/^[a-zA-Z][a-zA-Z0-9_-]{0,63}$/.test(name)
    ? 'Start with a letter. Use letters, numbers, underscores or hyphens.'
    : /^(owner|you)$/i.test(name) || taken.has(name.toLowerCase()) ? 'Choose an unused agent name.'
    : topic && (topic.startsWith('-') || !topic.split('.').every(part => /^(?:[a-zA-Z0-9_-]+|[#*])$/.test(part)))
      ? 'Use one topic pattern, like review.#, or leave it blank for direct messages only.'
    : !/^[a-zA-Z0-9][a-zA-Z0-9_-]*$/.test(thread) ? 'This thread ID cannot be used in a shell command.' : '';
  const command = `agora --url ${serviceUrl} --thread ${thread} ${harness} ${name}${topic ? ` --topic '${topic}'` : ''}${assist ? ' --assist' : ''}`;
  return <Dialog title="Connect agent" close={close}>
    <p>Run in a trusted terminal with Agora on your PATH and AGORA_TOKEN unset. If you started the server with a custom home, set AGORA_HOME to that directory first. The launcher saves the new agent’s credential locally and starts the agent.</p>
    <label>Terminal agent
      <select value={harness} onChange={event => setHarness(event.target.value)}>
        <option value="omp">omp</option>
        <option value="pi">Pi</option>
      </select>
    </label>
    <div className="fields">
      <label>New agent name
        <input data-focus maxLength={64} value={name} onChange={event => setName(event.target.value)} spellCheck={false} />
      </label>
      <label>Topic subscription
        <input maxLength={128} value={topic} onChange={event => setTopic(event.target.value)} spellCheck={false} placeholder="Direct messages only" />
      </label>
    </div>
    <label className="choice">
      <input type="checkbox" checked={assist} onChange={event => setAssist(event.target.checked)} />
      <span>Assist with requests<br /><span className="hint">Use /agora to accept work and review replies. Requests alone never start a model.</span></span>
    </label>
    {error ? <p className="warning" role="alert">{error}</p> : <>
      <pre>{command}</pre>
      <div className="row between">
        <span className="hint">No token in this command.</span>
        <CopyButton key={command} label="command" value={command} show />
      </div>
    </>}
    <p className="notice">The agent can read shared thread history. Agora does not cap external agent spending.</p>
  </Dialog>;
}

function Enroll({ close }: { close: () => void }) {
  const { api, thread } = useSpace();
  const [name, setName] = useState('');
  const [bindings, setBindings] = useState('');
  const [credentials, setCredentials] = useState<Enrollment>();
  const enroll = useCommand(() => api.write('enroll', {
    thread, name: name.trim(), topics: bindings.trim().split(/[\s,]+/).filter(Boolean),
  }), setCredentials);
  if (credentials) return <Dialog title={`${credentials.name} enrolled`} close={close}>
    <p>Copy these values into the agent’s environment before closing. The scoped token is shown only here. Never put it in a message.</p>
    {([['AGORA_URL', serviceUrl], ['AGORA_THREAD', credentials.thread], ['AGORA_TOKEN', credentials.token]] as const).map(([key, value]) =>
      <label key={key}>{key}
        <span className="row nowrap">
          <input readOnly value={value} onFocus={event => event.target.select()} spellCheck={false} />
          <CopyButton value={value} label={key} />
        </span>
      </label>)}
    <button className="primary" onClick={close}>Done</button>
  </Dialog>;
  return <Dialog title="Enroll agent" close={close} busy={enroll.isPending}>
    <form className="stack" onSubmit={submit(enroll.mutate)}>
      <label>Agent name
        <input required data-focus placeholder="e.g. reviewer" maxLength={64} value={name} onChange={event => setName(event.target.value)} />
      </label>
      <label>Topic subscriptions
        <input placeholder="build.*, review.#" spellCheck={false} value={bindings} onChange={event => setBindings(event.target.value)} />
      </label>
      <p>Separate patterns with commas. <code>*</code> matches one segment, <code>#</code> matches zero or more. Leave blank for direct messages only.</p>
      <p className="notice">Only enroll trusted agents. Subscriptions route work; they don’t restrict access to shared thread history.</p>
      <Failure error={enroll.error} />
      <Actions close={close} busy={enroll.isPending}>Enroll agent</Actions>
    </form>
  </Dialog>;
}

export function EnrollButton() {
  const [show, setShow] = useState(false);
  return <>
    <button className="primary" onClick={() => setShow(true)}><UserPlus />Enroll agent</button>
    {show && <Enroll close={() => setShow(false)} />}
  </>;
}

function Revoke({ agent, close }: { agent: Agent; close: () => void }) {
  const { api, thread } = useSpace();
  const revoke = useCommand(() => api.write('revoke', { thread, agent: agent.id }), close);
  return <Dialog title="Revoke agent access?" close={close} busy={revoke.isPending}>
    <form className="stack" onSubmit={submit(revoke.mutate)}>
      <p>This invalidates <strong>{agent.name}</strong>’s token and blocks further access. Past messages stay in the thread. Check outstanding work before revoking access.</p>
      <Failure error={revoke.error} />
      <Actions close={close} busy={revoke.isPending} danger>Revoke access</Actions>
    </form>
  </Dialog>;
}

function Rename({ session, initial, close }: { session: string; initial: string; close: () => void }) {
  const { api, thread } = useSpace();
  const [name, setName] = useState(initial);
  const rename = useCommand(() => api.write('rename_session', { thread, session, name: name.trim() }), close);
  const tooLong = new TextEncoder().encode(name.trim()).length > 120;
  return <Dialog title="Rename session" close={close} busy={rename.isPending}>
    <form className="stack" onSubmit={submit(rename.mutate)}>
      <label>Session name
        <input required data-focus maxLength={120} value={name} onFocus={event => event.target.select()}
          onChange={event => setName(event.target.value)} />
      </label>
      <p className="hint">Shown in this work thread and on browsers paired with this session.</p>
      {tooLong && <p className="warning" role="alert">Use at most 120 UTF-8 bytes.</p>}
      <Failure error={rename.error} />
      <div className="row actions">
        <button type="button" disabled={rename.isPending} onClick={close}>Cancel</button>
        <button className="primary" disabled={rename.isPending || !name.trim() || name.trim() === initial || tooLong}>Save name</button>
      </div>
    </form>
  </Dialog>;
}

function Identity({ agent }: { agent: Agent }) {
  const [rename, setRename] = useState(false);
  const name = agent.session_name ?? agent.name;
  return <div className="row nowrap">
    <Bot className={agent.online && !agent.revoked ? 'success' : 'muted'} />
    <strong className="grow">{agent.local ? 'Local assistant' : name}</strong>
    {agent.steering && <button className="small quiet" title="Rename session" aria-label={`Rename ${name}`} onClick={() => setRename(true)}><Pencil /></button>}
    {rename && agent.steering && <Rename key={agent.steering} session={agent.steering} initial={name} close={() => setRename(false)} />}
    <span className={`tag ${agent.revoked ? 'danger' : agent.online ? 'success' : ''}`}>
      {agent.revoked ? 'Revoked' : agent.online ? 'Online' : 'Offline'}
    </span>
  </div>;
}

export function Roster({ open }: { open: () => void }) {
  const { agents, worker } = useSpace();
  const active = agents.filter(agent => !agent.revoked);
  return <section className="panel pad stack">
    <div className="row between">
      <h2 className="row"><Users />Agents</h2>
      <button className="small quiet" onClick={open}>{active.length ? 'Manage' : 'View all'}<ArrowRight /></button>
    </div>
    {active.slice(0, 6).map(agent => <Identity agent={agent} key={agent.id} />)}
    {active.length > 6 && <button className="small" onClick={open}>View all {active.length} agents</button>}
    {!active.length && <p>Connect a terminal or enable the local assistant to handle requests.</p>}
    <button onClick={open}>{worker?.pending ? `Assistant queue (${worker.pending})` : 'Local assistant'}<ArrowRight /></button>
    <EnrollButton />
  </section>;
}

export function Agents({ openBudget }: { openBudget: () => void }) {
  const { agents, worker } = useSpace();
  const external = agents.filter(agent => !agent.local);
  const [connect, setConnect] = useState(false);
  const [revoke, setRevoke] = useState<Agent>();
  const [target, setTarget] = useState<Agent>();
  return <>
    <Header title="Agents">
      <div className="row">
        <button onClick={() => setConnect(true)}><Terminal />Connect agent</button>
        <EnrollButton />
      </div>
    </Header>
    {worker && <Assistant worker={worker} openBudget={openBudget} />}
    <h2>External agents</h2>
    {!external.length && <Empty icon={Users} title="No external agents">Connect omp or Pi in one command or enroll a trusted agent manually.</Empty>}
    <div className="cards">
      {external.map(agent => <section key={agent.id} className="panel pad stack">
        <Identity agent={agent} />
        <div className="row meta">
          {agent.harness && <span>{agent.harness === 'omp+steer' ? 'omp' : agent.harness === 'pi+steer' ? 'Pi' : agent.harness}</span>}
          {agent.steering && <span>Steer available</span>}
          {agent.last_seen ? <span>Last seen <Time at={agent.last_seen} /></span> : 'Never connected'}
          <CopyButton label="agent ID" value={agent.id} />
        </div>
        <div className="row grow">
          {agent.topics.length ? agent.topics.map(topic => <code key={topic}>{topic}</code>) : <span className="muted">Direct messages only</span>}
        </div>
        {!agent.revoked && <div className="row between">
          <button onClick={() => setTarget(agent)}><Mail />Message</button>
          <button className="danger quiet" onClick={() => setRevoke(agent)}><Ban />Revoke</button>
        </div>}
      </section>)}
    </div>
    {connect && <ConnectAgent close={() => setConnect(false)} />}
    {revoke && <Revoke agent={revoke} close={() => setRevoke(undefined)} />}
    {target && <Dialog title={`Message ${target.session_name ?? target.name}`} close={() => setTarget(undefined)}>
      <Composer to={target.id} done={() => setTarget(undefined)} />
    </Dialog>}
  </>;
}
