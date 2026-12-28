import { useEffect, useState } from 'react';
import { ApiError, type MemoryDocument, type MemoryKind, type MemoryMeta } from './api';
import { Dialog, Failure, submit } from './ui';
import { useCommand } from './workspace';
import { facets, kinds, statuses, useDocument, type Scope } from './MemoryResults';
import { MemoryDiff } from './MemoryDiff';

type TextKind = Exclude<MemoryKind, 'attachment' | 'fact'>;
export type Draft = {
  id?: string; expected?: number; restoring?: number; collection?: string;
  path: string; kind: TextKind; body: string; meta: MemoryMeta; log?: boolean; operationId?: string;
};

const prefix = 'agora.memory.draft.';
export function clearMemoryDrafts() {
  for (const key of Object.keys(sessionStorage)) {
    if (key.startsWith(prefix)) sessionStorage.removeItem(key);
  }
}

function key(scope: Scope) {
  return prefix + (scope.thread?.id ?? 'private');
}

export function storedDraft(scope: Scope): Draft | undefined {
  const value = sessionStorage.getItem(key(scope));
  return value ? JSON.parse(value) : undefined;
}

export function newDraft(log: boolean): Draft {
  const now = new Date();
  const day = new Date(now.getTime() - now.getTimezoneOffset() * 60000).toISOString().slice(0, 10);
  return { log, path: '', kind: log ? 'journal' : 'note', body: '', meta: log ? { day } : {} };
}

export function revisionDraft(doc: MemoryDocument, current: MemoryDocument): Draft {
  if (current.kind === 'fact' || current.kind === 'attachment') throw new Error('Read-only memory');
  return {
    id: current.id, expected: current.revision, collection: current.collection,
    restoring: doc.revision !== current.revision ? doc.revision : undefined,
    path: current.collection ? current.path : doc.path, kind: current.kind, body: doc.body, meta: doc.meta,
  };
}

function Conflict({ scope, draft, resolve }: { scope: Scope; draft: Draft & { id: string; expected: number }; resolve: (draft: Draft) => void }) {
  const original = useDocument(scope, { id: draft.id, revision: draft.expected });
  const latest = useDocument(scope, { id: draft.id });
  const base = original.data;
  const current = latest.data;
  function rebase(base: MemoryDocument, current: MemoryDocument) {
    const meta = { ...current.meta };
    for (const field of ['day', 'source', 'owner', 'next', 'status', 'type'] as const) {
      if (draft.meta[field] !== base.meta[field]) meta[field] = draft.meta[field];
    }
    resolve({
      ...draft, expected: current.revision,
      path: draft.restoring || draft.path !== base.path ? draft.path : current.path,
      body: draft.restoring || draft.body !== base.body ? draft.body : current.body,
      meta: draft.restoring ? draft.meta : meta,
    });
  }
  return <section className="notice stack" aria-label="Resolve conflict">
    <Failure error={latest.error} retry={() => latest.refetch()} />
    <Failure error={original.error} retry={() => original.refetch()} />
    {base && current && current.revision !== draft.expected && <>
      <p className="warning">Your draft is safe. {current.deleted ? 'This note was deleted.' : 'The saved revision changed.'} Review the differences and merge your text above. Saving after review creates another revision.</p>
      <MemoryDiff before={current} after={draft} from={`Saved revision ${current.revision}`} to="Your draft" />
      <details><summary>Full saved text</summary><pre>{current.body}</pre></details>
      <p>{draft.restoring ? 'Restoring replaces all fields.' : 'Keep your changed fields and use the latest values for unchanged fields.'}</p>
      <button type="button" onClick={() => rebase(base, current)}>Use revision {current.revision} as base</button>
    </>}
  </section>;
}

export function MemoryEditor({ scope, initial, close, saved }: {
  scope: Scope; initial: Draft; close: (draft?: Draft) => void; saved: (id: string) => void;
}) {
  const [draft, setDraft] = useState(initial);
  const [full, setFull] = useState(false);
  const { id, expected, path, kind, body, meta, log, restoring } = draft;
  const thread = scope.thread?.id;
  const save = useCommand(() => log
    ? scope.api.write('memory_log', { thread, day: meta.day!, body, source: meta.source, status: meta.status, owner: meta.owner, next: meta.next }, draft.operationId)
    : scope.api.write('memory_save', { thread, id, expected, path, kind, body, meta }, draft.operationId), result => {
      sessionStorage.removeItem(key(scope));
      saved(result.id);
    });
  const busy = save.isPending;
  const conflict = save.error instanceof ApiError && save.error.status === 409;
  function change(patch: Partial<Draft>) {
    setDraft({ ...draft, ...patch, operationId: crypto.randomUUID() });
    if (save.error && !conflict) save.reset();
  }
  function field(name: string, value: string) {
    change({ meta: { ...meta, [name]: value || undefined } });
  }
  function persist() {
    if (!draft.operationId) return;
    try {
      sessionStorage.setItem(key(scope), JSON.stringify(draft));
      setFull(false);
    } catch (error) {
      if (!(error instanceof DOMException && error.name === 'QuotaExceededError')) throw error;
      sessionStorage.removeItem(key(scope));
      setFull(true);
    }
  }
  useEffect(() => {
    if (!draft.operationId || busy) return;
    const timer = window.setTimeout(persist, 300);
    window.addEventListener('pagehide', persist);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('pagehide', persist);
    };
  }, [draft, busy]);
  function pause() {
    persist();
    close(draft.operationId ? draft : undefined);
  }
  function discard() {
    sessionStorage.removeItem(key(scope));
    close();
  }
  const title = log ? 'Journal entry' : restoring ? `Restore revision ${restoring}` : id ? 'Edit note' : 'New note';
  const label = log ? 'Append entry' : id ? 'Save revision' : 'Save note';
  const ready = !!body.trim() && (log ? !!meta.day : !!path.trim()) && !busy;
  return <Dialog wide title={title} close={pause} busy={busy}>
    <form className="stack" autoComplete="off" onSubmit={submit(() => {
      if (!ready) return;
      persist();
      save.mutate();
    })}>
      <p className={thread ? 'notice warning' : 'hint'}>{thread
        ? <>Everyone in <strong>{scope.thread?.title}</strong> can read this and its revision history.</>
        : 'Private to this workspace’s owner.'} {expected && `Based on revision ${expected}.`}</p>
      {!log && <>
        <label>Note path
          <input required data-focus={id ? undefined : true} value={path} disabled={busy || !!draft.collection} placeholder="Projects/Release.md" onChange={event => change({ path: event.target.value })} />
        </label>
        <div className="fields">
          <label>Kind
            <select value={kind} disabled={busy || !!id} onChange={event => change({ kind: event.target.value as TextKind })}>
              {kinds(!!thread).map(value => <option key={value}>{value}</option>)}
            </select>
          </label>
          <label>Category
            <select value={meta.type ?? ''} disabled={busy} onChange={event => field('type', event.target.value)}>
              <option value="">Uncategorized</option>
              {meta.type && !facets.some(value => value === meta.type) && <option>{meta.type}</option>}
              {facets.map(value => <option key={value}>{value}</option>)}
            </select>
          </label>
        </div>
        {(kind === 'policy' || kind === 'preference') && <p className="notice warning">This revision requires explicit owner activation. Saving here does not activate instructions.</p>}
      </>}
      <label>{log ? 'Entry' : 'Body'}
        <textarea required data-focus={log || !!id || undefined} rows={log ? 5 : 12} disabled={busy} value={body}
          placeholder="Record the change and rationale. Link related notes with [[Note path]]." onChange={event => change({ body: event.target.value })} />
      </label>
      <label>Source
        <input value={meta.source ?? ''} disabled={busy} placeholder="Citation, note path or URL" onChange={event => field('source', event.target.value)} />
      </label>
      <div className="fields">
        <label>Local day<input type="date" max="9999-12-31" required={log} disabled={busy} value={meta.day ?? ''} onChange={event => field('day', event.target.value)} /></label>
        <label>Status
          <select value={meta.status ?? ''} disabled={busy} onChange={event => field('status', event.target.value)}>
            <option value="">Not tracked</option>
            {meta.status && !statuses.includes(meta.status) && <option>{meta.status}</option>}
            {statuses.map(value => <option key={value}>{value}</option>)}
          </select>
        </label>
        <label>Owner<input value={meta.owner ?? ''} disabled={busy} onChange={event => field('owner', event.target.value)} /></label>
      </div>
      <label>Next action<input value={meta.next ?? ''} disabled={busy} onChange={event => field('next', event.target.value)} /></label>
      <Failure error={save.error} />
      {conflict && id && expected && <Conflict scope={scope} draft={{ ...draft, id, expected }} resolve={value => {
        change(value);
        save.reset();
      }} />}
      {full ? <p className="warning" role="alert">Not enough browser storage. Save before leaving this page.</p>
        : <p className="hint">Drafts stay in this tab until saved, discarded or disconnected.</p>}
      <div className="row actions">
        {draft.operationId && <button type="button" disabled={busy} className="quiet danger" onClick={discard}>Discard draft</button>}
        <button type="button" disabled={busy} onClick={pause}>{draft.operationId ? 'Keep draft' : 'Cancel'}</button>
        <button className="primary" disabled={!ready}>{busy ? 'Saving…' : label}</button>
      </div>
    </form>
  </Dialog>;
}
