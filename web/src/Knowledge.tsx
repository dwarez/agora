import { useState } from 'react';
import { BookOpen, FolderOpen, History, MessageSquare, Pencil, Plus, Search, X } from 'lucide-react';
import { Notes } from './LocalNotes';
import type { Fact, Message } from './api';
import { Dialog, Empty, Failure, Header, More, submit, Time } from './ui';
import { useCommand, usePages, useSpace } from './workspace';

type MessageDraft = 'direct' | { value: string; source: string };

export function useMessageFact() {
  const [draft, setDraft] = useState<MessageDraft>();
  function review(message: Message) {
    setDraft(message.kind === 'direct' ? 'direct' : {
      value: message.body, source: `agora:message:${message.id}`,
    });
  }
  return { review, editor: draft && <Editor draft={draft} close={() => setDraft(undefined)} /> };
}

const encoder = new TextEncoder();
function exceeds(text: string, limit: number) {
  return text.length > limit || (text.length * 3 > limit && encoder.encode(text).length > limit);
}

function Editor({ fact, draft, close }: { fact?: Fact; draft?: MessageDraft; close: () => void }) {
  const { api, thread, threads } = useSpace();
  const direct = draft === 'direct';
  const seed = direct ? undefined : draft ?? fact;
  const [key, setKey] = useState(fact?.key ?? '');
  const [value, setValue] = useState(seed?.value ?? '');
  const [source, setSource] = useState(seed?.source ?? '');
  const [confirmed, setConfirmed] = useState(false);
  const issue = exceeds(key.trim(), 200) ? 'Shorten the key to 200 UTF-8 bytes or less.'
    : exceeds(value.trim(), 4096) ? 'Shorten the value to 4096 UTF-8 bytes or less.'
    : exceeds(source.trim(), 1024) ? 'Shorten the source to 1024 UTF-8 bytes or less.' : undefined;
  const ready = !!key.trim() && !!value.trim() && !issue;
  const save = useCommand(() => api.write('remember', {
    thread, key: key.trim(), value: value.trim(), source: source.trim() || undefined, expected: fact?.revision,
  }), close);
  const canSave = ready && (!direct || confirmed) && !save.isPending;
  return <Dialog title={fact ? `Revise ${fact.key}` : draft ? 'Save to Knowledge' : 'New fact'} close={close} busy={save.isPending}>
    <form className="stack" autoComplete="off" onSubmit={submit(() => { if (canSave) save.mutate(); })}>
      {direct && <p className="notice warning">Direct messages are private. Write a public summary without private details. No message text or link will be copied.</p>}
      {!fact && <label>Key
        <input required data-focus value={key} placeholder="e.g. serving.default" disabled={save.isPending}
          onChange={event => { setKey(event.target.value); setConfirmed(false); }} />
      </label>}
      <label>{direct ? 'Public summary' : 'Value'}
        <textarea required data-focus rows={6} value={value} disabled={save.isPending}
          onChange={event => { setValue(event.target.value); setConfirmed(false); }} />
      </label>
      {!direct && <label>Source (optional)
        <input value={source} placeholder="Evidence, reference or URL" disabled={save.isPending} onChange={event => setSource(event.target.value)} />
      </label>}
      {issue && <p role="alert" className="warning">{issue}</p>}
      <p>{fact && `Based on revision ${fact.revision}. `}All agents in <strong>{threads.find(t => t.id === thread)?.title}</strong> can read this fact. Only you can revise it.</p>
      {direct && <label className="choice">
        <input type="checkbox" required checked={confirmed} disabled={!ready || save.isPending} onChange={event => setConfirmed(event.target.checked)} />
        I reviewed the key and summary and want to share both with this thread.
      </label>}
      <Failure error={save.error} />
      <div className="row actions">
        <button type="button" disabled={save.isPending} onClick={close}>Cancel</button>
        <button className="primary" type="submit" disabled={!canSave}>
          {save.isPending ? 'Working…' : direct ? 'Share summary' : fact ? 'Save revision' : 'Save fact'}
        </button>
      </div>
    </form>
  </Dialog>;
}

function Evidence({ fact }: { fact: Fact }) {
  const { name, showMessage } = useSpace();
  const message = fact.source?.match(/^agora:message:([0-9a-f]{32})$/)?.[1];
  return <>
    <div className="prose">{fact.value}</div>
    {fact.source && <div className="row hint">
      <span>Source: {fact.source}</span>
      {message && <button className="small" onClick={() => showMessage(message)}><MessageSquare />Open conversation</button>}
    </div>}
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
