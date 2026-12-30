import { useMutation, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import type { Client, Incident } from './api';
import { Dialog } from './ui';

export function Report({ api, incident, close }: { api: Client; incident: Incident; close: () => void }) {
  const [details, setDetails] = useState(true);
  const [frames, setFrames] = useState(true);
  const [description, setDescription] = useState('');
  const preview = useQuery({
    queryKey: ['report', incident],
    queryFn: ({ signal }) => api.previewReport(incident, signal),
    staleTime: Infinity,
    retry: false,
  });
  const send = useMutation({ mutationFn: api.sendReport.bind(api), retry: false, networkMode: 'always' });
  const error = preview.data?.report.error;
  const report = preview.data && { ...preview.data.report,
    error: !details || !error ? undefined : frames ? error : { code: error.code, message: error.message },
    user_description: description.trim() || undefined,
  };
  return <Dialog title="Report an error" close={close} busy={send.isPending}>
    {preview.isPending && <p role="status">Preparing a local preview…</p>}
    {preview.isError && <p role="alert">Couldn’t load the preview. Nothing was sent. If the service is down, run <code>agora report connection</code> in a terminal.</p>}
    {preview.data && report && send.isIdle && <>
      <p>Thanks for helping us debug this. Review exactly what goes to the maintainer’s private Hugging Face Bucket.</p>
      <label>What went wrong? (optional)
        <textarea rows={2} maxLength={500} autoComplete="off" spellCheck={false} value={description}
          onChange={event => setDescription(event.target.value)} />
      </label>
      <p className="warning">Your text is sent as written. Leave out names, credentials and private data.</p>
      {error && <label className="choice"><input type="checkbox" checked={details} onChange={e => setDetails(e.target.checked)} />Include error code and explanation</label>}
      {details && (error?.source || error?.stack?.length) ? <label className="choice"><input type="checkbox" checked={frames} onChange={e => setFrames(e.target.checked)} />Include Agora source location and call path</label> : null}
      <pre>{JSON.stringify(report, null, 2)}</pre>
      <p className="meta prose">Via <code>{preview.data.destination}</code></p>
      <p>No raw errors, logs or workspace content are collected. Hugging Face sees your source IP. This is separate from install telemetry.</p>
      <div className="row actions">
        <button type="button" data-focus onClick={close}>Cancel</button>
        <button type="button" className="primary" onClick={() => send.mutate({ ...preview.data, report })}>Send report once</button>
      </div>
    </>}
    {send.isPending && <p role="status">Sending report…</p>}
    {send.isError && <p role="alert">We couldn’t confirm delivery. Agora won’t retry automatically.</p>}
    {send.isSuccess && <p role="status">Thanks! Your report was received.</p>}
    {(preview.isError || send.isError || send.isSuccess) && <div className="row actions"><button type="button" onClick={close}>Done</button></div>}
  </Dialog>;
}
