import { useInfiniteQuery, useQuery, type QueryKey } from '@tanstack/react-query';
import { Notebook } from 'lucide-react';
import type { Client, MemoryFilter, MemoryDocument, MemorySummary, Thread } from './api';
import { Empty, Failure, More, Time } from './ui';

export type Scope = { api: Client; thread?: Thread };
export type Target = { id: string; revision?: number };
export type Open = (target: Target) => void;
export const statuses = ['open', 'blocked', 'decided', 'done'];
export const facets = ['project', 'person', 'topic'] as const;
export function kinds(shared: boolean) {
  const common = ['note', 'guide', 'decision', 'journal'];
  return shared ? common : [...common, 'policy', 'preference'];
}

export function useDocument({ api, thread }: Scope, target: Target, enabled = true) {
  return useQuery({
    enabled,
    queryKey: ['memory', thread?.id, 'document', target.id, target.revision],
    queryFn: ({ signal }) => api.read('memory_get', { thread: thread?.id, ...target }, signal),
    staleTime: target.revision ? Infinity : 0,
  });
}

function useResults<T>(key: QueryKey, load: (offset: number, signal: AbortSignal) => Promise<{ items: T[]; more: boolean }>) {
  return useInfiniteQuery({
    queryKey: key,
    initialPageParam: 0,
    queryFn: ({ pageParam, signal }) => load(pageParam, signal),
    getNextPageParam: (last, _, offset) => last.more ? offset + last.items.length : undefined,
  });
}

export function Attribution({ item }: { item: MemorySummary | MemoryDocument }) {
  return <div className="row meta">
    <span className="tag">{item.kind}</span>
    <span>rev {item.revision}</span><span>{item.actor}</span><Time at={item.created_at} />
    {item.collection && <span className="tag">{item.collection}</span>}
    {item.meta.type && <span>{item.meta.type}</span>}
    {item.meta.day && <span>{item.meta.day}</span>}
    {item.meta.status && <span className="tag">{item.meta.status}</span>}
    {item.meta.owner && <span>Owner: {item.meta.owner}</span>}
  </div>;
}

export function Results({ scope: { api, thread }, filters, historyId, open }: {
  scope: Scope; filters?: MemoryFilter; historyId?: string; open: Open;
}) {
  const result = useResults(['memory', thread?.id, 'results', historyId, filters], (offset, signal) => historyId
    ? api.read('memory_history', { thread: thread?.id, id: historyId, offset }, signal)
    : api.read('memory_search', { thread: thread?.id, ...filters, offset }, signal));
  return <>
    <Failure error={result.error} retry={() => result.refetch()} />
    {result.isPending && <p role="status">Loading memory…</p>}
    {result.data && (result.data.pages[0].items.length ? <div className="panel divided">
      {result.data.pages.map(page => page.items.map(item => <article key={`${item.id}:${item.revision}`} className="stack pad message">
        <div className="row between">
          <button className="memory-link" onClick={() => open({ id: item.id, revision: historyId ? item.revision : undefined })}>
            {historyId ? `Revision ${item.revision}` : item.path}
          </button>
          {historyId && <span className="hint">{item.path}</span>}
        </div>
        <Attribution item={item} />
        {item.snippet && <div className="prose">{item.snippet}</div>}
        {item.meta.next && <p>Next: {item.meta.next}</p>}
        {item.meta.source && <p className="hint">Source: {item.meta.source}</p>}
        {item.reason && <span className="hint">{item.reason}</span>}
      </article>))}
    </div> : filters?.backlink ? <p>No backlinks in this scope.</p>
      : <Empty icon={Notebook} title="No matching notes">Change the filters or start a new note.</Empty>)}
    <More result={result} />
  </>;
}

export function Sessions({ scope: { api, thread }, open }: { scope: Scope; open: Open }) {
  const result = useResults(['memory', thread?.id, 'sessions'], (offset, signal) =>
    api.read('memory_sessions', { thread: thread?.id, offset }, signal));
  return <>
    <h2>Session context</h2>
    <Failure error={result.error} retry={() => result.refetch()} />
    {result.isPending && <p role="status">Loading sessions…</p>}
    {result.data && !result.data.pages[0].items.length && <p>No context recorded in this scope.</p>}
    {result.data?.pages.map(page => page.items.map(session => <article className="panel pad stack" key={`${session.session}:${session.created_at}`}>
      <h2>{session.session}</h2>
      <div className="row meta"><span>{session.actor}</span><Time at={session.created_at} /><span>{session.bytes.toLocaleString()} bytes</span></div>
      {session.items.map(item => <div className="row" key={`${item.id}:${item.revision}`}>
        <button className="memory-link" onClick={() => open({ id: item.id, revision: item.revision })}>{item.path}, rev {item.revision}</button>
        <span className="tag">{item.kind}</span><span>{item.reason}</span>
      </div>)}
      {!session.items.length && <p>No notes attached.</p>}
    </article>))}
    <More result={result} />
  </>;
}
