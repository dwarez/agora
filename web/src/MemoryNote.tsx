import { useMemo, useState } from 'react';
import { Download, History, Link2, Pencil, RotateCcw, Trash2 } from 'lucide-react';
import type { MemoryDocument } from './api';
import { useCommand } from './workspace';
import { Actions, CopyButton, Dialog, Failure, submit } from './ui';
import { Attribution, Results, useDocument, type Target, type Scope, type Open } from './MemoryResults';
import { MemoryDiff } from './MemoryDiff';
import { revisionDraft, type Draft } from './MemoryEditor';

type Navigation = { open: Open; find: (path: string) => void; message?: (id: string) => void };

function Citation({ value, nav }: { value: string; nav: Navigation }) {
  const memory = /^agora:memory:([0-9a-f]{32}):(\d+)$/.exec(value);
  if (memory) return <button className="memory-link" onClick={() => nav.open({ id: memory[1], revision: Number(memory[2]) })}>{value}</button>;
  const message = /^agora:message:([0-9a-f]{32})$/.exec(value);
  if (message && nav.message) return <button className="memory-link" onClick={() => nav.message!(message[1])}>Open conversation</button>;
  if (/^https?:\/\//i.test(value)) {
    return <a className="memory-link" href={value} rel="noopener noreferrer" target="_blank">{value}</a>;
  }
  if (message || /^[a-z][a-z0-9+.-]*:/i.test(value)) return <span>{value}</span>;
  const path = value.replace(/:\d+(?:-\d+)?$/, '').replace(/^\[\[|\]\]$/g, '');
  return <button className="memory-link" onClick={() => nav.find(path)}>{value}</button>;
}

function Evidence({ doc, nav }: { doc: MemoryDocument; nav: Navigation }) {
  const { source, links, aliases, tags } = doc.meta;
  const [expanded, setExpanded] = useState(false);
  const [limit, setLimit] = useState(20);
  const references = useMemo(() => {
    const values = new Set(links);
    if (doc.kind !== 'attachment') {
      for (const match of doc.body.matchAll(/agora:(?:memory:[0-9a-f]{32}:\d+|message:[0-9a-f]{32})|https?:\/\/[^\s<>"'\])]+/gi)) {
        values.add(match[0].replace(/[.,;:!?]+$/, ''));
      }
    }
    if (source) values.delete(source);
    return Array.from(values);
  }, [doc, links, source]);
  return <>
    {!!aliases?.length && <p>Aliases: {aliases.join(', ')}</p>}
    {!!tags?.length && <div className="row">{tags.map(tag => <span className="tag" key={tag}>{tag}</span>)}</div>}
    {source && <div className="row">Source: <Citation value={source} nav={nav} /></div>}
    {!!references.length && <div className="row">
      Links: {references.slice(0, limit).map(value => <Citation key={value} value={value} nav={nav} />)}
      {references.length > limit && <button className="small" onClick={() => setLimit(limit + 20)}>More links</button>}
    </div>}
    {doc.origin && <div className="row hint">
      <span>Source SHA-256: {doc.origin}</span>
      {doc.revision > 1 && <button className="small" onClick={() => nav.open({ id: doc.id, revision: 1 })}>First import</button>}
    </div>}
    {!!Object.keys(doc.meta).length && <details onToggle={event => setExpanded(event.currentTarget.open)}>
      <summary>All metadata</summary>{expanded && <pre>{JSON.stringify(doc.meta, null, 2)}</pre>}
    </details>}
  </>;
}

function download(doc: MemoryDocument) {
  const binary = atob(doc.body);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }));
  link.download = doc.path.split('/').at(-1)!;
  link.click();
  URL.revokeObjectURL(link.href);
}

function DeleteNote({ scope, doc, close, saved }: { scope: Scope; doc: MemoryDocument; close: () => void; saved: (id: string) => void }) {
  const remove = useCommand(() => scope.api.write('memory_delete', { thread: scope.thread?.id, id: doc.id, expected: doc.revision }), result => {
    close();
    saved(result.id);
  });
  return <Dialog title="Delete note?" close={close} busy={remove.isPending}>
    <form className="stack" onSubmit={submit(remove.mutate)}>
      <p>Remove <strong>{doc.path}</strong> at revision {doc.revision} from search. Previous revisions remain accessible by citation.</p>
      <Failure error={remove.error} />
      <Actions close={close} busy={remove.isPending} danger>Delete note</Actions>
    </form>
  </Dialog>;
}

function Note({ scope, doc, latest, nav, edit, saved }: {
  scope: Scope; doc: MemoryDocument; latest: MemoryDocument; nav: Navigation;
  edit?: (draft: Draft) => void; saved: (id: string) => void;
}) {
  const [history, setHistory] = useState(false);
  const [backlinks, setBacklinks] = useState(false);
  const [deleting, setDeleting] = useState<MemoryDocument>();
  const old = doc.revision !== latest.revision;
  const writable = doc.kind !== 'fact' && doc.kind !== 'attachment' && latest.kind !== 'attachment';
  const citation = `agora:memory:${doc.id}:${doc.revision}`;
  return <>
    <article className="panel pad stack">
      <div className="row between">
        <h2>{doc.path}</h2>
        <div className="row">
          {writable && !doc.deleted && <button onClick={() => edit?.(revisionDraft(doc, latest))} disabled={!edit}>
            {old ? <><RotateCcw />Restore revision {doc.revision}</> : <><Pencil />Edit note</>}
          </button>}
          {writable && !old && !doc.deleted && <button className="icon quiet danger" aria-label="Delete note" disabled={!edit} onClick={() => setDeleting(doc)}><Trash2 /></button>}
        </div>
      </div>
      <Attribution item={doc} />
      {doc.deleted && <p className="notice warning">Deleted. Open Revisions to restore an earlier version.</p>}
      {doc.kind === 'fact' && !doc.current && <p className="notice warning">This fact was superseded. Open Knowledge for the latest revision.</p>}
      {old && <div className="row notice warning">
        Superseded by revision {latest.revision}{latest.deleted ? ' (deleted)' : ''}.
        <button onClick={() => nav.open({ id: latest.id })}>Open current</button>
      </div>}
      {doc.meta.next && <p>Next: {doc.meta.next}</p>}
      {!doc.deleted && (doc.kind === 'attachment'
        ? <button onClick={() => download(doc)}><Download />Download attachment</button>
        : <div className="prose">{doc.body}</div>)}
      <Evidence doc={doc} nav={nav} />
      <div className="row hint"><span>{citation}</span><CopyButton value={citation} label="citation" /></div>
      {old && writable && <MemoryDiff before={doc} after={latest} from={`Revision ${doc.revision}`} to={`Current revision ${latest.revision}`} />}
      <div className="row">
        {doc.kind !== 'fact' && <button aria-expanded={history} onClick={() => setHistory(!history)}><History />Revisions</button>}
        <button aria-expanded={backlinks} onClick={() => setBacklinks(!backlinks)}><Link2 />Backlinks</button>
      </div>
    </article>
    {backlinks && <section className="stack" aria-label="Backlinks">
      <h2>Links to {doc.path}</h2>
      <Results scope={scope} filters={{ backlink: doc.path }} open={nav.open} />
    </section>}
    {history && <section className="stack" aria-label="Revision history">
      <h2>Revision history</h2>
      <Results scope={scope} historyId={doc.id} open={nav.open} />
    </section>}
    {deleting && <DeleteNote scope={scope} doc={deleting} close={() => setDeleting(undefined)} saved={saved} />}
  </>;
}

export function MemoryNote({ target, scope, ...props }: {
  target: Target; scope: Scope; nav: Navigation; edit?: (draft: Draft) => void; saved: (id: string) => void;
}) {
  const doc = useDocument(scope, target);
  const latest = useDocument(scope, { id: target.id }, !!target.revision);
  const current = target.revision ? latest : doc;
  return <>
    <Failure error={doc.error} retry={() => doc.refetch()} />
    {target.revision && <Failure error={current.error} retry={() => current.refetch()} />}
    {(doc.isPending || current.isPending) && <p role="status">Opening note…</p>}
    {doc.data && current.data && <Note scope={scope} doc={doc.data} latest={current.data} {...props} />}
  </>;
}
