import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { keepPreviousData, QueryClient, QueryClientProvider, useQuery, useQueryClient } from '@tanstack/react-query';
import { BookOpen, ClipboardList, Inbox, KeyRound, ListChecks, LogOut, MessagesSquare, Moon, Notebook, Plus, ScrollText, Smartphone, Sun, Users, Wallet } from 'lucide-react';
import { ApiError, Client, serviceUrl, type Incident, type Snapshot } from './api';
import { useCommand, useLive, Workspace } from './workspace';
import { Brand, Dialog, Failure, ReportContext, submit } from './ui';
import { Report } from './Report';
import { Remote } from './Remote';
import { Threads, useThreadSidebar } from './Threads';
import { Agents, UnassignedAgents } from './Agents';
import { MessageDialog, Messages } from './Messages';
import { Knowledge } from './Knowledge';
import { Memory } from './Memory';
import { clearMemoryDrafts } from './MemoryEditor';
import { Journal, Traces } from './Records';
import { Spending, WorkspaceGuard } from './Spending';
import { Queue } from './Queue';
import './styles.css';

const sessionKey = 'agora.owner';
const fragment = new URLSearchParams(location.hash.slice(1));
if (fragment.has('token')) {
  const thread = fragment.get('inbox');
  history.replaceState(thread ? { thread, page: 'Inbox' } : null, '', location.pathname + location.search);
  if (sessionStorage.getItem(sessionKey) !== fragment.get('token')) clearMemoryDrafts();
  sessionStorage.setItem(sessionKey, fragment.get('token')!);
  fragment.delete('token');
}

function ThemeButton() {
  const [light, setLight] = useState(localStorage.getItem('agora.theme') === 'light');
  useEffect(() => {
    const theme = light ? 'light' : 'dark';
    document.documentElement.dataset.theme = theme;
    localStorage.setItem('agora.theme', theme);
  }, [light]);
  const label = `Use ${light ? 'dark' : 'light'} theme`;
  return <button className="icon" aria-label={label} title={label} onClick={() => setLight(!light)}>
    {light ? <Moon /> : <Sun />}
  </button>;
}

function App() {
  const [token, setToken] = useState(sessionStorage.getItem(sessionKey));
  const [secret, setSecret] = useState('');
  const [error, setError] = useState('');
  function disconnect(message = '') {
    sessionStorage.removeItem(sessionKey);
    clearMemoryDrafts();
    history.replaceState(null, '');
    setError(message);
    setToken(null);
  }
  if (token) return <Session token={token} disconnect={disconnect} />;
  return <main className="gate">
    <div className="row between"><Brand /><ThemeButton /></div>
    <form className="panel pad stack" onSubmit={submit(() => {
      clearMemoryDrafts();
      sessionStorage.setItem(sessionKey, secret.trim());
      setToken(secret.trim());
      setSecret('');
    })}>
      <h1>Connect to your workspace</h1>
      <p>Run <code>agora --url {serviceUrl} open</code> with the same workspace directory as the server, or enter its owner token.</p>
      {error && <div role="alert" className="notice error">{error}</div>}
      <label>Owner token
        <input required autoComplete="off" type="password" value={secret} onChange={event => setSecret(event.target.value)} />
      </label>
      <button className="primary" disabled={!secret.trim()}><KeyRound />Connect</button>
    </form>
  </main>;
}

type SessionProps = { token: string; disconnect: (message?: string) => void };
function Session(props: SessionProps) {
  const [client] = useState(() => new QueryClient({
    defaultOptions: {
      queries: { retry: false, gcTime: 0, networkMode: 'always' },
      mutations: { retry: false, gcTime: 0, networkMode: 'always' },
    },
  }));
  return <QueryClientProvider client={client}><Dashboard {...props} /></QueryClientProvider>;
}

function NewThread({ api, select }: { api: Client; select: (id: string) => void }) {
  const [title, setTitle] = useState('');
  const create = useCommand(() => api.write('create_thread', { title: title.trim() }), thread => select(thread.id));
  return <form className="stack" onSubmit={submit(create.mutate)}>
    <label>Thread title
      <input data-focus required maxLength={120} placeholder="e.g. Release planning" value={title}
        onChange={event => setTitle(event.target.value)} disabled={create.isPending} />
    </label>
    <Failure error={create.error} />
    <button className="primary" disabled={create.isPending || !title.trim()}><Plus />Create thread</button>
  </form>;
}

function Dashboard({ token, disconnect }: SessionProps) {
  const api = useMemo(() => new Client(token), [token]);
  const [report, setReport] = useState<Incident>();
  const client = useQueryClient();
  const [selected, setSelected] = useState<string | undefined>(() => history.state?.thread);
  const [page, setPage] = useState<Page>(() => {
    const saved = history.state?.page;
    return saved === 'Archived' || tabs.some(([label]) => label === saved) ? saved : 'Messages';
  });
  const [message, showMessage] = useState<string | undefined>(() => history.state?.message);
  useEffect(() => {
    const memory = page === 'Memory' ? history.state?.memory : undefined;
    history.replaceState({ thread: selected, page, message, memory }, '');
  }, [selected, page, message]);
  const [creating, setCreating] = useState(false);
  const [remote, setRemote] = useState(false);
  const snapshot = useQuery({
    queryKey: ['snapshot', selected],
    queryFn: ({ signal }) => api.read('snapshot', { thread: selected }, signal),
    placeholderData: keepPreviousData,
    refetchInterval: 10000,
    refetchIntervalInBackground: true,
  });
  const { data: workspace, error, isPlaceholderData } = snapshot;
  const data = isPlaceholderData ? undefined : workspace;
  const live = useLive(token, workspace?.seq);
  useEffect(() => {
    if (error instanceof ApiError && error.status === 401) disconnect(error.message);
    else if (data && data.me.id !== 'owner') disconnect('Use an owner token, not an agent token.');
    else if (!selected && data?.thread) {
      client.setQueryData(['snapshot', data.thread], data);
      setSelected(data.thread);
    }
  }, [data, error, disconnect, selected, client]);

  const current = selected ?? workspace?.thread;
  const sidebar = useThreadSidebar();
  function select(id: string, destination: Page = 'Messages') {
    setCreating(false);
    setSelected(id);
    setPage(destination);
    showMessage(undefined);
    window.scrollTo(0, 0);
  }

  return <div className={`shell dashboard${current && workspace ? ' with-threads' : ''}`}>
    <ReportContext.Provider value={setReport}>
    {report && <Report api={api} incident={report} close={() => setReport(undefined)} />}
    <Brand />
    {current && workspace && <Threads threads={workspace.threads} current={current} hide={sidebar.hide}
      select={select} create={() => setCreating(true)} />}
    <div className="tools row">
      <span className={`connection ${error ? 'danger' : live ? 'success' : ''}`} role="status">
        <i className="dot" />{error ? 'Offline' : live ? 'Live' : workspace ? 'Polling' : 'Connecting'}
      </span>
      {workspace?.me.id === 'owner' && <button className="remote-open" aria-label="Remote" aria-haspopup="dialog"
        data-testid="remote-open" onClick={() => setRemote(true)}><Smartphone /><span>Remote</span></button>}
      <ThemeButton />
      <button className="icon" title="Disconnect" aria-label="Disconnect" onClick={() => disconnect()}><LogOut /></button>
    </div>
    <main className="stack">
      <Failure error={error} retry={() => snapshot.refetch()} />
      {!error && !!data?.omp_presence?.length && <UnassignedAgents labels={data.omp_presence} />}
      {(snapshot.isPending || isPlaceholderData) && <p role="status">Loading workspace…</p>}
      {data?.me.id === 'owner' && <>
        {data.thread
          ? <ThreadView api={api} data={data} thread={data.thread} key={data.thread} page={page} setPage={setPage}
              showThreads={sidebar.show} message={message} showMessage={showMessage} />
          : <nav aria-label="Workspace sections">
            <button aria-current={page !== 'Memory' ? 'page' : undefined} onClick={() => setPage('Messages')}><Plus />First thread</button>
            <button aria-current={page === 'Memory' ? 'page' : undefined} onClick={() => setPage('Memory')}><Notebook />Memory</button>
          </nav>}
        {page === 'Memory'
          ? <Memory api={api} thread={data.threads.find(item => item.id === data.thread)} showMessage={showMessage} />
          : !data.thread && <section className="welcome panel stack">
            <div className="motif" aria-hidden="true"><img src="/agora.svg" alt="" width="64" height="64" /></div>
            <h1>Create your first thread</h1>
            <p>Give a project its own messages, shared knowledge and agent roster. Steer can start an agent turn. Agora’s budget does not cap external sessions.</p>
            <NewThread api={api} select={select} />
          </section>}
      </>}
    </main>
    {remote && <Remote api={api} close={() => setRemote(false)} />}
    {creating && <Dialog title="New thread" close={() => setCreating(false)}>
      <NewThread api={api} select={select} />
    </Dialog>}
    </ReportContext.Provider>
  </div>;
}

const tabs = [
  ['Messages', MessagesSquare], ['Inbox', Inbox], ['Queue', ListChecks], ['Agents', Users], ['Knowledge', BookOpen],
  ['Memory', Notebook], ['Journal', ClipboardList], ['Traces', ScrollText], ['Budget', Wallet],
] as const;
type Page = (typeof tabs)[number][0] | 'Archived';

function ThreadView({ api, data, thread, page, setPage, showThreads, message, showMessage }: {
  api: Client; data: Snapshot; thread: string; page: Page;
  showThreads: React.ReactElement | null;
  setPage: (page: Page) => void;
  message?: string; showMessage: (id?: string) => void;
}) {
  const client = useQueryClient();
  const inbox = useQuery({
    queryKey: ['thread', thread, 'inbox'],
    queryFn: ({ signal }) => api.read('inbox', { thread }, signal),
  });
  useEffect(() => {
    void client.invalidateQueries({ queryKey: ['thread', thread] });
  }, [client, thread, data.seq]);
  const names = useMemo(() => {
    const labels = new Map([[data.me.id, data.me.name]]);
    for (const agent of data.agents) labels.set(agent.id, agent.session_name ?? agent.name);
    return labels;
  }, [data.me, data.agents]);
  const messages = inbox.data?.messages ?? [];
  const activeTab = page === 'Archived' ? 'Inbox' : page;
  const badges: Partial<Record<Page, number>> = {
    Inbox: (data.threads.find(item => item.id === thread)?.pending ?? 0)
      - data.charges.filter(charge => charge.status === 'uncertain').length,
    Agents: data.worker?.pending,
    Budget: data.charges.filter(charge => charge.status === 'uncertain').length,
  };
  return <Workspace.Provider value={{ ...data, api, thread, inbox: messages, showMessage, name: id => names.get(id) ?? id }}>
    <nav aria-label="Thread sections">
      {showThreads}
      {tabs.map(([label, Icon]) => <button key={label} aria-current={activeTab === label ? 'page' : undefined}
        onClick={() => setPage(label)}>
        <Icon />{label}{!!badges[label] && <span className="badge">{badges[label]}</span>}
      </button>)}
    </nav>
    <WorkspaceGuard manage={() => setPage('Budget')} />
    <Failure error={inbox.error} retry={() => inbox.refetch()} />
    {(page === 'Messages' || page === 'Inbox' || page === 'Archived') &&
      <Messages view={page} loading={inbox.isPending} more={inbox.data?.more} unavailable={inbox.isError} open={setPage} />}
    {page === 'Queue' && <Queue open={setPage} />}
    {page === 'Agents' && <Agents openBudget={() => setPage('Budget')} />}
    {page === 'Knowledge' && <Knowledge />}
    {page === 'Journal' && <Journal />}
    {page === 'Traces' && <Traces />}
    {page === 'Budget' && <Spending />}
    {message && <MessageDialog key={message} id={message} close={() => showMessage(undefined)} />}
  </Workspace.Provider>;
}

createRoot(document.getElementById('root')!).render(<App />);
