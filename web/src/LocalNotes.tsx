import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowLeft, FileText, FolderOpen, Search } from 'lucide-react';
import { excerpt, markdown, readNote, type Match, type Results } from './notes';
import { Dialog, Failure, submit } from './ui';
import { useCommand, useSpace } from './workspace';

type Selection = { file: File; lines: string[]; line: number };

function Preview({ selection, back, close, shared }: {
  selection: Selection; back: () => void; close: () => void; shared: () => void;
}) {
  const { thread, threads, api } = useSpace();
  const { file, lines, line } = selection;
  const [start, setStart] = useState(String(line));
  const [end, setEnd] = useState(String(line));
  const [key, setKey] = useState('');
  const range = useMemo(() => excerpt(file, lines, Number(start), Number(end)), [file, lines, start, end]);
  const share = useCommand((input: { key: string; value: string; source: string }) => api.write('remember', { thread, ...input }), shared);
  return <Dialog wide title="Review excerpt" close={close} busy={share.isPending}>
    <div className="row between">
      <button className="small" onClick={back} disabled={share.isPending}><ArrowLeft />Back to results</button>
      <span className="hint">{file.name} / {lines.length} lines</span>
    </div>
    <div className="fields">
      <label>First line<input type="number" min="1" max={lines.length} value={start} onChange={event => setStart(event.target.value)} /></label>
      <label>Last line<input type="number" min="1" max={lines.length} value={end} onChange={event => setEnd(event.target.value)} /></label>
    </div>
    {range.error ? <p role="alert" className="warning">{range.error}</p> : <>
      <div className="row between meta"><strong>Source: {range.source}</strong><span>{range.bytes} / 4096 bytes</span></div>
      <pre className="panel pad note-preview">{range.value}</pre>
    </>}
    <label>New fact key<input required maxLength={200} autoComplete="off" value={key} placeholder="e.g. release.decision" onChange={event => setKey(event.target.value)} /></label>
    <p className="notice warning">Only this key, excerpt and source will be saved. All agents in <strong>{threads.find(t => t.id === thread)?.title}</strong> can read them. Agent context may reach model providers. Check for private details, including the filename.</p>
    <Failure error={share.error} />
    <div className="row actions">
      <button className="primary" disabled={!key.trim() || !range.value || share.isPending} onClick={() => {
        if (range.value) share.mutate({ key: key.trim(), value: range.value, source: range.source });
      }}>Share excerpt with thread</button>
    </div>
  </Dialog>;
}

export function Notes({ close, shared }: { close: () => void; shared: () => void }) {
  const [files, setFiles] = useState<File[]>([]);
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<Results>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<Error | null>(null);
  const [selection, setSelection] = useState<Selection>();
  const single = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);
  const worker = useRef<Worker | null>(null);
  useEffect(() => () => worker.current?.terminate(), []);

  function reset() {
    worker.current?.terminate();
    worker.current = null;
    setResults(undefined);
    setBusy(false);
    setError(null);
  }
  function pick(input: HTMLInputElement) {
    if (!input.files?.length) return;
    const notes = Array.from(input.files).filter(markdown);
    input.value = '';
    reset();
    setFiles(notes);
    if (!notes.length) setError(new Error('Choose non-hidden Markdown files with the .md extension.'));
  }
  function search() {
    if (!query.trim() || !files.length || busy) return;
    reset();
    setBusy(true);
    const runner = new Worker(new URL('./notes.worker.ts', import.meta.url), { type: 'module' });
    worker.current = runner;
    runner.onmessage = ({ data }: MessageEvent<Results>) => {
      if (worker.current !== runner) return;
      setResults(data);
      setBusy(false);
      if (!data.more) runner.terminate();
    };
    runner.onerror = () => {
      if (worker.current !== runner) return;
      reset();
      setError(new Error('Local search failed. Choose the files again.'));
    };
    runner.postMessage({ files, query });
  }
  async function open(match: Match) {
    setBusy(true);
    const file = files[match.index];
    const lines = await readNote(file);
    if (lines) setSelection({ file, lines, line: match.line });
    else setError(new Error('The note is unavailable or changed. Select the file again.'));
    setBusy(false);
  }
  if (selection) return <Preview selection={selection} back={() => setSelection(undefined)} close={close} shared={shared} />;
  return <Dialog wide title="Search local notes" close={close}>
    <p>Search Markdown on this device. Nothing is sent to Agora until you review and share an excerpt. Closing this window discards the selection.</p>
    <div className="row">
      <input hidden ref={single} type="file" multiple accept=".md" onChange={event => pick(event.currentTarget)} />
      <input hidden ref={node => { folder.current = node; node?.setAttribute('webkitdirectory', ''); }} type="file" multiple onChange={event => pick(event.currentTarget)} />
      <button disabled={busy} onClick={() => single.current?.click()}><FileText />Choose files</button>
      <button disabled={busy} onClick={() => folder.current?.click()}><FolderOpen />Choose folder</button>
      {!!files.length && <span className="hint">{files.length} Markdown {files.length === 1 ? 'file' : 'files'}</span>}
    </div>
    <form className="row nowrap" onSubmit={submit(search)}>
      <input aria-label="Search note contents" type="search" value={query} disabled={busy} autoComplete="off" spellCheck={false}
        placeholder="Search note contents…" onChange={event => { reset(); setQuery(event.target.value); }} />
      <button disabled={busy || !files.length || !query.trim()}><Search />Find</button>
    </form>
    <Failure error={error} />
    {busy && <div className="row between"><span role="status">Reading locally…</span>
      {worker.current && !results?.matches.length && <button onClick={reset}>Stop search</button>}
    </div>}
    {results && <>
      {results.skipped > 0 && <p className="warning">Skipped {results.skipped} unreadable, invalid UTF-8 or oversized files (4 MiB maximum per note).</p>}
      {!results.matches.length && <p>No matching lines.</p>}
      <div className="divided">{results.matches.map(match => {
        const file = files[match.index];
        return <article className="stack inset" key={`${match.index}:${match.line}`}>
          <div className="row between"><strong>{file.webkitRelativePath || file.name}:{match.line}</strong>
            <button disabled={busy} onClick={() => open(match)}>Review excerpt</button>
          </div>
          <div className="prose">{match.snippet}</div>
        </article>;
      })}</div>
      {results.more && <button disabled={busy} onClick={event => {
        event.currentTarget.closest('dialog')?.scrollTo(0, 0);
        setBusy(true);
        setResults(undefined);
        worker.current?.postMessage(null);
      }}>Next matches</button>}
    </>}
  </Dialog>;
}
