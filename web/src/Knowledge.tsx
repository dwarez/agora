import { useState } from 'react';
import { BookOpen, FolderOpen, History, Pencil, Plus, Search, X } from 'lucide-react';
import { Notes } from './LocalNotes';
import type { Fact } from './api';
import { Actions, Dialog, Empty, Failure, Header, More, submit, Time } from './ui';
import { useCommand, usePages, useSpace } from './workspace';

function Editor({ fact, close }: { fact?: Fact; close: () => void }) {
  const { api, thread } = useSpace();
  const [key, setKey] = useState(fact?.key ?? '');
  const [value, setValue] = useState(fact?.value ?? '');
  const [source, setSource] = useState(fact?.source ?? '');
  const save = useCommand(() => api.write('remember', {
    thread, key: key.trim(), value: value.trim(), source: source.trim() || undefined, expected: fact?.revision,
  }), close);
  return <Dialog title={fact ? `Revise ${fact.key}` : 'New fact'} close={close} busy={save.isPending}>
    <form className="stack" onSubmit={submit(save.mutate)}>
      {!fact && <label>Key
        <input required data-focus maxLength={200} value={key} placeholder="e.g. serving.default" onChange={event => setKey(event.target.value)} />
      </label>}
      <label>Value
        <textarea required data-focus rows={6} maxLength={4096} value={value} onChange={event => setValue(event.target.value)} />
      </label>
      <label>Source (optional)
        <input maxLength={1024} value={source} placeholder="Evidence, reference or URL" onChange={event => setSource(event.target.value)} />
      </label>
      <p>{fact && `Based on revision ${fact.revision}. `}All agents in this thread can read owner-authored facts, but only you can revise them.</p>
      <Failure error={save.error} />
      <Actions close={close} busy={save.isPending}>{fact ? 'Save revision' : 'Save fact'}</Actions>
    </form>
  </Dialog>;
}

function Evidence({ fact }: { fact: Fact }) {
  const { name } = useSpace();
  return <>
    <div className="prose">{fact.value}</div>
    {fact.source && <div className="hint">Source: {fact.source}</div>}
    <div className="row meta">
      <span className="tag">rev {fact.revision}</span><span>{name(fact.actor)}</span><Time at={fact.created_at} />
    </div>
  </>;
}

function Revisions({ subject, close }: { subject: string; close: () => void }) {
  const { thread, api } = useSpace();
  const revisions = usePages<Fact, string>(['revisions', subject],
    async (before, signal) => (await api.read('revisions', { thread, key: subject, before }, signal)).facts,
    page => page.length === 100 ? page.at(-1)?.id : undefined,
  );
  return <Dialog title={`Revisions: ${subject}`} close={close} wide>
    <Failure error={revisions.error} retry={() => revisions.refetch()} />
    {revisions.isPending && <p role="status">Loading revisions…</p>}
    <div className="divided">
      {revisions.data?.pages.map(page => page.map(fact => <article key={fact.id} className="stack inset">
        <Evidence fact={fact} />
      </article>))}
    </div>
    <More result={revisions} />
  </Dialog>;
}

export function Knowledge() {
  const { api, thread } = useSpace();
  const [input, setInput] = useState('');
  const [query, setQuery] = useState('');
  const [edit, setEdit] = useState<Fact | 'new'>();
  const [history, setHistory] = useState<string>();
  const [notes, setNotes] = useState(false);
  const result = usePages<Fact, string>(['search', query],
    async (before, signal) => (await api.read('search', { thread, query, before }, signal)).facts,
    page => page.length === 100 ? page.at(-1)?.id : undefined,
  );
  return <>
    <Header title="Knowledge">
      <div className="row">
        <button onClick={() => setNotes(true)}><FolderOpen />Local notes</button>
        <button className="primary" onClick={() => setEdit('new')}><Plus />New fact</button>
      </div>
    </Header>
    <form className="row nowrap" role="search" onSubmit={submit(() => setQuery(input.trim()))}>
      <input type="search" aria-label="Search knowledge" maxLength={200} placeholder="Search facts…" value={input}
        onChange={event => {
          setInput(event.target.value);
          if (!event.target.value) setQuery('');
        }} />
      <button><Search />Search</button>
    </form>
    {query && <div className="row">
      <span>Results for “{query}”</span>
      <button className="small quiet" onClick={() => { setInput(''); setQuery(''); }}><X />Clear search</button>
    </div>}
    <Failure error={result.error} retry={() => result.refetch()} />
    {result.isPending && <p role="status">Loading facts…</p>}
    {result.data && (result.data.pages[0].length ? <div className="panel divided">
      {result.data.pages.map(page => page.map(fact => <article key={fact.id} className="stack pad">
        <div className="row">
          <h2 className="grow">{fact.key}</h2>
          <button className="small quiet" onClick={() => setHistory(fact.key)}><History />Revisions</button>
          <button className="small" onClick={() => setEdit(fact)}><Pencil />Edit</button>
        </div>
        <Evidence fact={fact} />
      </article>))}
    </div> : <Empty icon={BookOpen} title={query ? 'No matching facts' : 'No shared knowledge yet'}>
      {query ? 'Try another search.' : 'Save a decision with its source. Future corrections retain the previous revisions.'}
    </Empty>)}
    <More result={result} />
    {edit && <Editor fact={edit === 'new' ? undefined : edit} close={() => {
      setEdit(undefined);
      setInput('');
      setQuery('');
    }} />}
    {history && <Revisions subject={history} close={() => setHistory(undefined)} />}
    {notes && <Notes close={() => setNotes(false)} shared={() => {
      setNotes(false);
      setInput('');
      setQuery('');
    }} />}
  </>;
}
