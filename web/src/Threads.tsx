import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowDownWideNarrow, Hash, Inbox, PanelLeft, PanelLeftClose, PanelLeftOpen, Plus, Search } from 'lucide-react';
import type { Snapshot } from './api';
import { CopyButton, Dialog } from './ui';

type Navigation = {
  threads: Snapshot['threads'];
  current: string;
  select: (id: string, page?: 'Inbox') => void;
  create: () => void;
};

const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
const orders = ['Last activity', 'Name', 'Newest', 'Most pending'] as const;
type Order = typeof orders[number];
type ListProps = Navigation & { order: Order; sort: (order: Order) => void };

function ThreadList({ threads, current, select, create, order, sort }: ListProps) {
  const [query, setQuery] = useState('');
  const filter = query.trim().toLowerCase();
  const matches = filter ? threads.filter(thread => thread.title.toLowerCase().includes(filter)) : threads;
  function choose(id: string, page?: 'Inbox') {
    setQuery('');
    select(id, page);
  }
  return <div className="thread-list">
    <div className="thread-search">
      <Search />
      {!query && <kbd aria-hidden="true">{navigator.platform.startsWith('Mac') ? '⌘ K' : 'Ctrl K'}</kbd>}
      <input data-focus type="search" aria-label="Find a thread" placeholder="Find a thread" value={query}
        onChange={event => setQuery(event.target.value)} onKeyDown={event => {
          if (event.key === 'Enter' && matches.length && !event.nativeEvent.isComposing) choose(matches[0].id);
          if (event.key === 'Escape' && query) {
            event.preventDefault();
            setQuery('');
          }
        }} />
    </div>
    <label className="thread-order">
      <ArrowDownWideNarrow />
      <select aria-label="Sort threads" value={order} onChange={event => sort(event.target.value as Order)}>
        {orders.map(label => <option key={label}>{label}</option>)}
      </select>
    </label>
    <div className="thread-results">
      {matches.map(thread => <div key={thread.id} className="thread-row">
        <button className="thread-name" aria-current={current === thread.id ? 'true' : undefined}
          onClick={() => choose(thread.id)}><Hash /><span>{thread.title}</span></button>
        {thread.pending > 0 && <button className="thread-pending" aria-label={`${thread.pending} pending in ${thread.title}`}
          title="Open pending Inbox" onClick={() => choose(thread.id, 'Inbox')}>
          <span className="badge">{thread.pending}</span>
        </button>}
      </div>)}
      {!matches.length && <p role="status" className="hint">No matching threads</p>}
    </div>
    <button className="new-thread" onClick={() => { setQuery(''); create(); }}><Plus />New thread</button>
  </div>;
}

export function useThreadSidebar() {
  const [hidden, setHidden] = useState(() => localStorage.getItem('agora.threads.hidden') === 'true');
  const toggleButton = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);
  useEffect(() => {
    if (restoreFocus.current) toggleButton.current?.focus({ preventScroll: true });
    restoreFocus.current = false;
  }, [hidden]);
  const toggle = <button ref={toggleButton} className="small thread-toggle"
    aria-expanded={!hidden} aria-controls="thread-sidebar" onClick={() => {
      localStorage.setItem('agora.threads.hidden', String(!hidden));
      restoreFocus.current = true;
      setHidden(!hidden);
    }}>
    {hidden ? <><PanelLeftOpen />Show threads</> : <><PanelLeftClose />Hide</>}
  </button>;
  return { hide: hidden ? null : toggle, show: hidden ? toggle : null };
}

export function Threads({ hide, ...props }: Navigation & { hide: React.ReactElement | null }) {
  const [open, setOpen] = useState(false);
  const [order, setOrder] = useState<Order>(() => {
    const saved = localStorage.getItem('agora.threads.order');
    return orders.find(label => label === saved) ?? 'Newest';
  });
  function sort(value: Order) {
    localStorage.setItem('agora.threads.order', value);
    setOrder(value);
  }
  const sidebar = useRef<HTMLElement>(null);
  const { current, threads, select, create } = props;
  const sorted = useMemo(() => {
    if (order === 'Newest') return threads;
    return [...threads].sort((a, b) => {
      if (order === 'Name') return names.compare(a.title, b.title);
      if (order === 'Most pending' && a.pending !== b.pending) return b.pending - a.pending;
      return b.activity_seq - a.activity_seq;
    });
  }, [threads, order]);
  const active = threads.find(thread => thread.id === current);
  const other = threads.find(thread => thread.id !== current && thread.pending > 0);
  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== 'k' || document.querySelector('dialog[open]')) return;
      event.preventDefault();
      if (sidebar.current?.offsetWidth) sidebar.current.querySelector('input')?.select();
      else setOpen(true);
    }
    window.addEventListener('keydown', shortcut);
    return () => window.removeEventListener('keydown', shortcut);
  }, []);
  return <>
    <div className="thread-heading">
      <button className="thread-picker" aria-label="Switch thread" aria-haspopup="dialog" onClick={() => setOpen(true)}>
        <PanelLeft />Threads
      </button>
      <strong title={active?.title}>{active?.title}</strong>
      <CopyButton key={current} label="thread ID" value={current} />
    </div>
    <aside id="thread-sidebar" className="thread-sidebar" aria-label="Work threads" hidden={!hide} ref={sidebar}>
      <div className="row between"><h2>Work threads</h2>{hide}</div>
      <ThreadList {...props} threads={sorted} order={order} sort={sort} />
    </aside>
    {other && <button className="thread-alert notice warning" onClick={() => select(other.id, 'Inbox')}>
      <Inbox />{other.pending} pending in {other.title}
    </button>}
    {open && <Dialog title="Work threads" close={() => setOpen(false)}>
      <ThreadList threads={sorted} order={order} sort={sort} current={current} select={(id, page) => { setOpen(false); select(id, page); }}
        create={() => { setOpen(false); create(); }} />
    </Dialog>}
  </>;
}
