import { useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { ArrowLeft, CalendarPlus, Lock, Plus, Search, Users, X } from 'lucide-react';
import type { MemoryFilter, Thread } from './api';
import { Header, submit } from './ui';
import { facets, kinds, statuses, Results, Sessions, type Scope, type Target } from './MemoryResults';
import { MemoryEditor, newDraft, storedDraft, type Draft } from './MemoryEditor';
import { MemoryNote } from './MemoryNote';

function Filters({ shared, filters, apply }: { shared: boolean; filters: MemoryFilter; apply: (value: MemoryFilter) => void }) {
  const [values, setValues] = useState(filters);
  function update(key: keyof MemoryFilter, value: string) {
    setValues({ ...values, [key]: value || undefined });
  }
  function preset(filter: MemoryFilter) {
    setValues(filter);
    apply(filter);
  }
  return <form className="panel pad stack" role="search" aria-label="Filter memory" autoComplete="off" onSubmit={submit(() => apply(values))}>
    <div className="row nowrap">
      <input type="search" aria-label="Search memory" value={values.query ?? ''} placeholder="Search notes and evidence…" onChange={event => update('query', event.target.value)} />
      <button><Search />Search</button>
    </div>
    <div className="fields memory-filters">
      <label>Category
        <select value={values.facet ?? ''} onChange={event => update('facet', event.target.value)}>
          <option value="">All categories</option>
          {facets.map(facet => <option key={facet} value={facet}>{facet === 'person' ? 'People' : facet === 'project' ? 'Projects' : 'Topics'}</option>)}
        </select>
      </label>
      <label>Kind
        <select value={values.kind ?? ''} onChange={event => update('kind', event.target.value)}>
          <option value="">All kinds</option>
          {[...kinds(shared), 'attachment', ...(shared ? ['fact'] : [])].map(kind => <option key={kind}>{kind}</option>)}
        </select>
      </label>
      <label>Status
        <select value={values.status ?? ''} onChange={event => update('status', event.target.value)}>
          <option value="">Any status</option>
          {statuses.map(value => <option key={value}>{value}</option>)}
        </select>
      </label>
      <label>Local day<input type="date" max="9999-12-31" value={values.day ?? ''} onChange={event => update('day', event.target.value)} /></label>
      <label>Source<input placeholder="Contains…" value={values.source ?? ''} onChange={event => update('source', event.target.value)} /></label>
      <label>Collection<input placeholder="All collections" value={values.collection ?? ''} onChange={event => update('collection', event.target.value)} /></label>
    </div>
    <div className="row">
      <button type="button" className="small" onClick={() => preset({ kind: 'decision', status: 'open' })}>Open decisions</button>
      <button type="button" className="small" onClick={() => preset({ status: 'blocked' })}>Blocked</button>
      <button type="button" className="small" onClick={() => preset({ kind: 'journal' })}>Journal days</button>
      <button type="button" className="small quiet" onClick={() => preset({})}><X />Clear filters</button>
    </div>
  </form>;
}

function Desk({ scope, showMessage, initial }: { scope: Scope; showMessage: (id: string) => void; initial?: Target }) {
  const client = useQueryClient();
  const [filters, setFilters] = useState<MemoryFilter>({});
  const [sessions, setSessions] = useState(false);
  const [trail, setTrail] = useState<Target[]>(() => initial ? [initial] : []);
  const [draft, setDraft] = useState(() => storedDraft(scope));
  const [editing, setEditing] = useState(false);
  const target = trail.at(-1);
  const shared = !!scope.thread;
  function navigate(next: Target[]) {
    setTrail(next);
    history.replaceState({ ...history.state, memory: { thread: scope.thread?.id, target: next.at(-1) } }, '');
  }
  function open({ id, revision }: Target) {
    navigate([...trail, { id, revision }]);
  }
  function start(value: Draft) {
    setDraft(value);
    setEditing(true);
  }
  function saved(id: string) {
    setDraft(undefined);
    setEditing(false);
    void client.invalidateQueries({ queryKey: ['memory', scope.thread?.id] });
    navigate([{ id }]);
  }
  function find(query: string) {
    setSessions(false);
    setFilters({ query });
    navigate([]);
  }
  return <>
    <div className="row between">
      {scope.thread ? <p className="warning"><Users /> Shared with everyone in <strong>{scope.thread.title}</strong>.</p>
        : <p className="hint"><Lock /> Private to this workspace’s owner.</p>}
      {draft ? <button className="primary" onClick={() => setEditing(true)}>Resume draft</button>
        : <div className="row">
          <button onClick={() => start(newDraft(true))}><CalendarPlus />Journal entry</button>
          <button className="primary" onClick={() => start(newDraft(false))}><Plus />New note</button>
        </div>}
    </div>
    {target ? <>
      <div className="row">
        <button onClick={() => navigate(trail.slice(0, -1))}><ArrowLeft />{trail.length > 1 ? 'Previous note' : sessions ? 'Session context' : 'Results'}</button>
        {trail.length > 1 && <button className="quiet" onClick={() => navigate([])}>All results</button>}
      </div>
      <MemoryNote key={`${target.id}:${target.revision}`} scope={scope} target={target} saved={saved}
        nav={{ open, find, message: shared ? showMessage : undefined }} edit={draft ? undefined : start} />
    </> : <>
      <div className="row between">
        <h2>{sessions ? 'Attached evidence' : 'Browse memory'}</h2>
        <button onClick={() => setSessions(!sessions)}>{sessions ? 'Browse notes' : 'Session context'}</button>
      </div>
      {sessions ? <Sessions scope={scope} open={open} /> : <>
        <Filters filters={filters} shared={shared} apply={setFilters} />
        <Results scope={scope} filters={filters} open={open} />
      </>}
    </>}
    {editing && draft && <MemoryEditor scope={scope} initial={draft} saved={saved} close={next => {
      setEditing(false);
      setDraft(next);
    }} />}
  </>;
}

export function Memory({ api, thread, showMessage }: Scope & { showMessage: (id: string) => void }) {
  const [shared, setShared] = useState(() => !!thread && history.state?.memory?.thread === thread.id);
  const active = shared ? thread : undefined;
  function select(next?: Thread) {
    if (active?.id === next?.id) return;
    history.replaceState({ ...history.state, memory: { thread: next?.id } }, '');
    setShared(!!next);
  }
  return <>
    <Header title="Memory">
      {thread && <div className="segments" role="group" aria-label="Memory scope">
        <button aria-pressed={!shared} onClick={() => select()}><Lock />Private</button>
        <button aria-pressed={shared} onClick={() => select(thread)}><Users />This thread</button>
      </div>}
    </Header>
    <Desk key={active?.id ?? 'private'} scope={{ api, thread: active }} showMessage={showMessage}
      initial={history.state?.memory?.thread === active?.id ? history.state?.memory?.target : undefined} />
  </>;
}
