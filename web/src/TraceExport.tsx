import { useEffect, useMemo, useState } from 'react';
import { useMutation } from '@tanstack/react-query';
import { ArrowLeft, Download, Eye } from 'lucide-react';
import { prepareExport, textTurns, type Draft } from './sts';
import { CopyButton, Failure } from './ui';

function DownloadReview({ draft, back }: { draft: Draft; back: () => void }) {
  const [approved, setApproved] = useState(false);
  const [destination, setDestination] = useState('');
  const [url, setUrl] = useState('');
  useEffect(() => {
    const link = URL.createObjectURL(new Blob([draft.jsonl], { type: 'application/x-ndjson' }));
    setUrl(link);
    return () => URL.revokeObjectURL(link);
  }, [draft]);
  const parts = destination.split('/');
  const valid = parts.length === 2 && parts.every(part => /^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$/.test(part) && !/[.-]$/.test(part));
  const command = `agora archive upload-trace ./${draft.filename} ${destination} --reviewed-sha256 ${draft.digest}`;
  return <>
    <div className="row between">
      <button onClick={back}><ArrowLeft />Edit selection</button>
      <span className="meta">{draft.size.toLocaleString()} bytes / UTF-8</span>
    </div>
    <h2>Review exact STS JSONL</h2>
    <pre className="panel pad note-preview">{draft.jsonl}</pre>
    <div className="row meta"><span className="grow">SHA-256: {draft.digest}</span><CopyButton value={draft.digest} label="SHA-256" /></div>
    <label className="choice">
      <input type="checkbox" checked={approved} onChange={event => setApproved(event.target.checked)} />
      I reviewed every exported message for private content, credentials and injected context.
    </label>
    <button className="primary" disabled={!approved || !url} onClick={() => {
      const link = document.createElement('a');
      link.href = url;
      link.download = draft.filename;
      link.click();
    }}><Download />Download JSONL</button>
    {approved && <details>
      <summary>Optional: prepare a private Hugging Face dataset command</summary>
      <div className="stack">
        <p>There is no upload from this page. Running the command sends plaintext to an existing private dataset. Dataset history may retain it. Enable transfers with <code>agora hf enable</code>, sign in with <code>hf auth login</code> and run from the download directory.</p>
        <label>Dataset ID<input autoComplete="off" spellCheck={false} value={destination} placeholder="namespace/dataset" onChange={event => setDestination(event.target.value)} /></label>
        {destination && (valid ? <>
          <pre>{command}</pre><CopyButton label="upload command" key={command} value={command} show />
        </> : <p className="warning">Use namespace/dataset with letters, numbers, underscores, dots or hyphens.</p>)}
      </div>
    </details>}
  </>;
}

const pageSize = 20;
export function TraceExport({ rows, close }: { rows: string[]; close: () => void }) {
  const turns = useMemo(() => textTurns(rows), [rows]);
  const [start, setStart] = useState(0);
  const [selected, setSelected] = useState(new Map<number, string>());
  const draft = useMutation({ mutationFn: () => prepareExport(turns, selected) });
  function update(number: number, content?: string) {
    setSelected(previous => {
      const next = new Map(previous);
      if (content === undefined) next.delete(number);
      else next.set(number, content);
      return next;
    });
  }
  if (draft.data) return <DownloadReview draft={draft.data} back={draft.reset} />;
  return <>
    <div className="row between">
      <button onClick={close}><ArrowLeft />Back to transcript</button>
      <strong>{selected.size} of {turns.length} selected</strong>
    </div>
    <p>Build a separate text-only STS session. Select messages and edit out private details. System messages, tool records, reasoning and original metadata are excluded. The original trace is unchanged.</p>
    <p className="notice warning">User and assistant text can still contain secrets. Nothing is redacted automatically.</p>
    {turns.length === 0 && <p>No user or assistant text to export.</p>}
    <div className="divided">{turns.slice(start, start + pageSize).map(turn => {
      const text = selected.get(turn.number);
      return <article className="stack inset" key={turn.number}>
        <label className="row"><input type="checkbox" disabled={draft.isPending} checked={text !== undefined}
          onChange={event => update(turn.number, event.target.checked ? turn.content : undefined)} />
          Include {turn.role} message {turn.number}
        </label>
        {text !== undefined ? <textarea aria-label={`Export text ${turn.number}`} rows={5} value={text} spellCheck={false} disabled={draft.isPending}
          onChange={event => update(turn.number, event.target.value)} /> : <div className="prose">{turn.content.slice(0, 360)}{turn.content.length > 360 ? '…' : ''}</div>}
      </article>;
    })}</div>
    <Failure error={draft.error} />
    <div className="row between">
      <div className="row">
        {start > 0 && <button onClick={() => setStart(start - pageSize)}>Previous</button>}
        {start + pageSize < turns.length && <button onClick={() => setStart(start + pageSize)}>Next</button>}
      </div>
      <button className="primary" disabled={!selected.size || draft.isPending} onClick={() => draft.mutate()}><Eye />Preview export</button>
    </div>
  </>;
}
