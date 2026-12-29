import { useEffect, useRef, useState } from 'react';
import { Hash, Inbox, PanelLeft, Plus, Search } from 'lucide-react';
import type { Snapshot } from './api';
import { CopyButton, Dialog } from './ui';

type Navigation = {
  threads: Snapshot['threads'];
  current: string;
  select: (id: string, page?: 'Inbox') => void;
  create: () => void;
};

function ThreadList({ threads, current, select, create }: Navigation) {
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
      <input data-focus type="search" aria-label="Find a thread" placeholder="Find a thread" value={query}
        onChange={event => setQuery(event.target.value)} onKeyDown={event => {
          if (event.key === 'Enter' && matches.length && !event.nativeEvent.isComposing) choose(matches[0].id);
          if (event.key === 'Escape' && query) {
            event.preventDefault();
            setQuery('');
          }
        }} />
    </div>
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

export function Threads(props: Navigation) {
  const [open, setOpen] = useState(false);
  const sidebar = useRef<HTMLElement>(null);
  const { current, threads, select, create } = props;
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
    <aside className="thread-sidebar" aria-label="Work threads" ref={sidebar}>
      <div className="row between"><h2>Work threads</h2><kbd>{navigator.platform.startsWith('Mac') ? '⌘ K' : 'Ctrl K'}</kbd></div>
      <ThreadList {...props} />
    </aside>
    {other && <button className="thread-alert notice warning" onClick={() => select(other.id, 'Inbox')}>
      <Inbox />{other.pending} pending in {other.title}
    </button>}
    {open && <Dialog title="Work threads" close={() => setOpen(false)}>
      <ThreadList threads={threads} current={current} select={(id, page) => { setOpen(false); select(id, page); }}
        create={() => { setOpen(false); create(); }} />
    </Dialog>}
  </>;
}
