import { useEffect, useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { ClipboardList, Download, X } from 'lucide-react';
import type { Actor, Entry } from './api';
import { Dialog, Empty, Failure, Header, More, Time } from './ui';
import { usePages, useSpace } from './workspace';
import { handoff, localDay, nextPage, pageSize, shareable, type Selection } from './journalHandoff';

const categories = ['agent', 'budget', 'fact', 'message', 'request', 'rule', 'thread', 'trace', 'worker', 'workspace'];

function Handoff({ selection, close }: { selection: Selection; close: () => void }) {
  const through = selection.pages[0][0].seq;
  const draft = useQuery({
    queryKey: ['journal-handoff', selection.filters, through],
    queryFn: ({ signal }) => handoff(selection, signal),
    staleTime: Infinity,
  });
  const [url, setUrl] = useState('');
  useEffect(() => {
    if (!draft.data?.count) return;
    const link = URL.createObjectURL(draft.data.file);
    setUrl(link);
    return () => URL.revokeObjectURL(link);
  }, [draft.data]);
  return <Dialog title="Journal handoff" close={close}>
    <p>All matching pages through event <strong>#{through}</strong>, including older entries you haven’t loaded. Direct messages, their acknowledgments and trace activity are omitted.</p>
    <div className="prose">{selection.summary}</div>
    <p className="warning">Public event excerpts can contain sensitive text. Review the file before sharing it.</p>
    <Failure error={draft.error} retry={() => draft.refetch()} />
    {draft.isPending && <p role="status">Preparing Markdown…</p>}
    {draft.data && <p role="status">{draft.data.count ? `${draft.data.count.toLocaleString()} ${draft.data.count === 1 ? 'entry' : 'entries'} ready` : 'No public entries to download.'}</p>}
    <div className="row actions">
      <button onClick={close}>Close</button>
      <button className="primary" disabled={!url} onClick={() => {
        const link = document.createElement('a');
        link.href = url;
        link.download = `agora-journal-${through}.md`;
        link.click();
      }}><Download />Download Markdown</button>
    </div>
  </Dialog>;
}

export function Journal() {
  const { api, events, me, agents, thread, threads } = useSpace();
  const [all, setAll] = useState(false);
  const [input, setInput] = useState('');
  const [query, setQuery] = useState('');
  const [{ day, invalid }, setDay] = useState({ day: '', invalid: false });
  const [author, setAuthor] = useState<Actor>();
  const [category, setCategory] = useState('');
  const [selection, setSelection] = useState<Selection>();
  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(input.trim()), 250);
    return () => window.clearTimeout(timer);
  }, [input]);
  const filters = {
    thread: all ? undefined : thread, query: query || undefined,
    actor: author?.id, category: category || undefined, ...localDay(invalid ? '' : day),
  };
  const filtered = !!(query || day || invalid || author || category);
  const journal = usePages<Entry, number>(['journal', filters, invalid],
    async (before, signal) => invalid ? [] : (await api.read('journal', { ...filters, limit: pageSize, before }, signal)).events,
    nextPage, all || filtered ? undefined : events,
  );
  const titles = useMemo(() => new Map(threads.map(item => [item.id, item.title])), [threads]);
  const authors = useMemo(() => {
    const options = new Map([[me.id, me.name]]);
    for (const agent of agents) options.set(agent.id, `${agent.name}${agent.revoked ? ' (revoked)' : ''}`);
    if (all) {
      for (const page of journal.data?.pages ?? []) {
        for (const entry of page) {
          if (!options.has(entry.actor)) options.set(entry.actor, `${entry.actor_name}, ${titles.get(entry.thread) ?? entry.thread}`);
        }
      }
    }
    if (author) options.set(author.id, author.name);
    return options;
  }, [me, agents, all, journal.data, titles, author]);
  function clear() {
    setInput('');
    setQuery('');
    setDay({ day: '', invalid: false });
    setAuthor(undefined);
    setCategory('');
  }
  function prepare() {
    const pages = journal.data!.pages;
    const summary = [
      all ? 'All threads' : `Thread: ${titles.get(thread)} (${thread})`,
      day && `Day: ${day} (${Intl.DateTimeFormat().resolvedOptions().timeZone})`,
      author && `Author: ${author.name} (${author.id})`,
      category && `Category: ${category}`,
      query && `Details containing: ${query}`,
    ].filter(Boolean).join('\n');
    setSelection({ api, filters, pages, titles, summary });
  }
  const searching = query !== input.trim();
  return <>
    <Header title="Journal">
      <div className="segments" role="group" aria-label="Journal scope">
        <button aria-pressed={!all} onClick={() => {
          if (author && author.id !== me.id && !agents.some(agent => agent.id === author.id)) setAuthor(undefined);
          setAll(false);
        }}>This thread</button>
        <button aria-pressed={all} onClick={() => setAll(true)}>All threads</button>
      </div>
    </Header>
    <div className="fields" role="search" aria-label="Filter journal">
      <label>Event details
        <input type="search" placeholder="Search excerpts…" maxLength={200} value={input} onChange={event => setInput(event.target.value)} />
      </label>
      <label>Local day
        <input type="date" max="9999-12-31" value={day} aria-invalid={invalid}
          onChange={({ target }) => setDay({ day: target.value, invalid: !target.validity.valid })} />
      </label>
      <label>Author
        <select value={author?.id ?? ''} onChange={event => {
          const id = event.target.value;
          setAuthor(id ? { id, name: authors.get(id)! } : undefined);
        }}>
          <option value="">All authors</option>
          {Array.from(authors, ([id, name]) => <option value={id} key={id}>{name}</option>)}
        </select>
      </label>
      <label>Category
        <select value={category} onChange={event => setCategory(event.target.value)}>
          <option value="">All categories</option>
          {categories.map(kind => <option key={kind}>{kind}</option>)}
        </select>
      </label>
    </div>
    <div className="row">
      <span className="hint grow">{all ? 'Authors from this thread and loaded entries.' : 'Newest events first.'}</span>
      {(filtered || input) && <button className="quiet" onClick={clear}><X />Clear filters</button>}
      <button onClick={prepare} disabled={searching || !journal.data?.pages[0].length}><Download />Markdown handoff</button>
    </div>
    <Failure error={journal.error} retry={() => journal.refetch()} />
    {invalid && <p role="alert" className="error">Enter a valid local day or clear the date.</p>}
    {!invalid && (searching || journal.isPending) && <p role="status">Loading events…</p>}
    {!invalid && !searching && journal.data && (journal.data.pages[0].length ? <div className="panel divided">
      {journal.data.pages.map(page => page.map(entry => <article className="journal pad" key={entry.seq}>
        <div className="row meta"><span>#{entry.seq}</span><Time at={entry.created_at} /></div>
        <div className="stack">
          <div className="row">
            <strong>{entry.kind}</strong>
            <span className="muted">{entry.actor_name}</span>
            {all && <span className="tag">{titles.get(entry.thread)}</span>}
          </div>
          {entry.detail && shareable(entry) && <div className="prose">{entry.detail}</div>}
        </div>
      </article>))}
    </div> : <Empty icon={ClipboardList} title={filtered ? 'No matching events' : 'No journal entries'}>
      {filtered ? 'Change or clear the filters.' : 'Activity appears here in sequence order.'}
    </Empty>)}
    {!searching && <More result={journal} />}
    {selection && <Handoff selection={selection} close={() => setSelection(undefined)} />}
  </>;
}
