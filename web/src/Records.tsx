import { useMemo, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Eye, ScrollText, Trash2, Upload } from 'lucide-react';
import type { Trace } from './api';
import { Actions, CopyButton, Dialog, Empty, Failure, Header, More, submit, Time } from './ui';
import { useCommand, usePages, useSpace } from './workspace';
import { TraceExport } from './TraceExport';

export { Journal } from './Journal';

function ImportTrace({ close }: { close: () => void }) {
  const { api, thread } = useSpace();
  const [title, setTitle] = useState('');
  const [file, setFile] = useState<File>();
  const save = useCommand(async () => {
    if (!file || file.size > 8 * 1024 * 1024) throw new Error('Choose a trace no larger than 8 MiB.');
    return api.write('trace', { thread, title: title.trim(), jsonl: await file.text() });
  }, close);
  return <Dialog title="Import trace" close={close} busy={save.isPending}>
    <form className="stack" onSubmit={submit(save.mutate)}>
      <label>Trace title
        <input data-focus required maxLength={200} value={title} onChange={event => setTitle(event.target.value)} />
      </label>
      <label>STS JSONL file (up to 8 MiB)
        <input required type="file" accept=".jsonl,.ndjson" onChange={event => setFile(event.target.files?.[0])} />
      </label>
      <p>Use a session record followed by message records. The title is visible to agents in this thread. Raw content may contain secrets; review it before importing.</p>
      <Failure error={save.error} />
      <Actions close={close} busy={save.isPending}>Import locally</Actions>
    </form>
  </Dialog>;
}

function DeleteTrace({ trace, close }: { trace: Trace; close: () => void }) {
  const { api, thread } = useSpace();
  const remove = useCommand(() => api.write('delete_trace', { thread, id: trace.id }), close);
  return <Dialog title="Delete trace?" close={close} busy={remove.isPending}>
    <form className="stack" onSubmit={submit(remove.mutate)}>
      <p>This removes <strong>{trace.title}</strong> and its metadata from this workspace. Saved facts, exports and backups are unchanged.</p>
      <Failure error={remove.error} />
      <Actions close={close} busy={remove.isPending} danger>Delete trace</Actions>
    </form>
  </Dialog>;
}

type TraceMessage = {
  role: string;
  content: string;
  model?: string;
  timestamp?: number;
  reasoningContent?: string;
  toolCalls?: { id: string; function: { name: string; arguments: string } }[];
  toolCallId?: string;
};

function Transcript({ jsonl }: { jsonl: string }) {
  const [count, setCount] = useState(50);
  const [raw, setRaw] = useState(false);
  const [exporting, setExporting] = useState(false);
  const rows = useMemo(() => jsonl.trimEnd().split('\n'), [jsonl]);
  if (exporting) return <TraceExport rows={rows} close={() => setExporting(false)} />;
  const session: { harness: string; id: string; name?: string } = JSON.parse(rows[0]);
  return <>
    <div className="row">
      <strong>{session.harness}</strong>
      <span className="muted grow">{session.name || session.id} ({rows.length - 1} {rows.length === 2 ? 'message' : 'messages'})</span>
      <button onClick={() => setExporting(true)}>Prepare text export</button>
      <button aria-pressed={raw} onClick={() => setRaw(!raw)}>{raw ? 'Transcript' : 'Raw JSONL'}</button>
    </div>
    {raw ? <pre>{jsonl}</pre> : <>
      <div className="divided">
        {rows.slice(1, count + 1).map((row, index) => {
          const { message }: { message: TraceMessage } = JSON.parse(row);
          return <article key={index} className="stack inset">
            <div className="row meta">
              <span className="tag">{message.role}</span>{message.model}
              {message.timestamp !== undefined && Math.abs(message.timestamp) <= 8.64e15 && <Time at={message.timestamp} />}
            </div>
            {message.reasoningContent && <details><summary>Reasoning</summary><pre>{message.reasoningContent}</pre></details>}
            {message.toolCallId && <code>{message.toolCallId}</code>}
            {message.content && <div className="prose">{message.content}</div>}
            {message.toolCalls?.map((call, i) => <details key={i}>
              <summary>{call.function.name}: {call.id}</summary><pre>{call.function.arguments}</pre>
            </details>)}
          </article>;
        })}
      </div>
      {rows.length > count + 1 && <button onClick={() => setCount(count + 50)}>Show next messages</button>}
    </>}
  </>;
}

function TraceDialog({ trace, close }: { trace: Trace; close: () => void }) {
  const { api, thread } = useSpace();
  const query = useQuery({
    queryKey: ['trace', thread, trace.id],
    queryFn: ({ signal }) => api.read('get_trace', { thread, id: trace.id }, signal),
    staleTime: Infinity,
  });
  return <Dialog title={trace.title} close={close} wide>
    <Failure error={query.error} retry={() => query.refetch()} />
    {query.isPending && <p role="status">Loading trace…</p>}
    {query.data && <Transcript jsonl={query.data.jsonl} />}
  </Dialog>;
}

export function Traces() {
  const { api, thread, name } = useSpace();
  const [importing, setImporting] = useState(false);
  const [view, setView] = useState<Trace>();
  const [remove, setRemove] = useState<Trace>();
  const traces = usePages<Trace, string>(['traces'],
    async (before, signal) => (await api.read('traces', { thread, before }, signal)).traces,
    page => page.length === 100 ? page.at(-1)?.id : undefined,
  );
  return <>
    <Header title="Traces">
      <button className="primary" onClick={() => setImporting(true)}><Upload />Import trace</button>
    </Header>
    <p>Only you and the recording agent can inspect a trace. Importing it doesn’t publish it or add it to knowledge.</p>
    <Failure error={traces.error} retry={() => traces.refetch()} />
    {traces.isPending && <p role="status">Loading traces…</p>}
    {traces.data && (traces.data.pages[0].length ? <div className="panel divided">
      {traces.data.pages.map(page => page.map(trace => <article className="row pad" key={trace.id}>
        <div className="stack grow">
          <h2>{trace.title}</h2>
          <div className="row meta">{name(trace.actor)} <Time at={trace.created_at} /><CopyButton value={trace.id} label="trace ID" /></div>
        </div>
        <button onClick={() => setView(trace)}><Eye />Inspect</button>
        <button className="danger quiet icon" aria-label={`Delete ${trace.title}`} title="Delete trace" onClick={() => setRemove(trace)}><Trash2 /></button>
      </article>))}
    </div> : <Empty icon={ScrollText} title="No traces recorded">Import a local STS session to inspect its messages and tool calls.</Empty>)}
    <More result={traces} />
    {importing && <ImportTrace close={() => setImporting(false)} />}
    {view && <TraceDialog trace={view} close={() => setView(undefined)} />}
    {remove && <DeleteTrace trace={remove} close={() => setRemove(undefined)} />}
  </>;
}
