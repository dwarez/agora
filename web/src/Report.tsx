import { useMutation, useQuery } from '@tanstack/react-query';
import { type Client } from './api';
import { Dialog } from './ui';

export function Report({ api, code, close }: { api: Client; code: string; close: () => void }) {
  const preview = useQuery({
    queryKey: ['report', code],
    queryFn: ({ signal }) => api.previewReport(code, signal),
    staleTime: Infinity,
    retry: false,
  });
  const send = useMutation({ mutationFn: api.sendReport.bind(api), retry: false, networkMode: 'always' });
  return <Dialog title="Report an error" close={close} busy={send.isPending}>
    {preview.isPending && <p role="status">Preparing a local preview…</p>}
    {preview.isError && <p role="alert">Couldn’t load the preview. Nothing was sent. If the service is down, run <code>agora report connection</code> in a terminal.</p>}
    {preview.data && send.isIdle && <>
      <p>Thanks for helping us improve Agora. Only these four fields will go to the maintainer’s private Hugging Face Bucket.</p>
      <pre>{JSON.stringify(preview.data.report, null, 2)}</pre>
      <p className="meta prose">Via <code>{preview.data.destination}</code></p>
      <p>No error text, logs, personal IDs or workspace content. Hugging Face sees your source IP. This is separate from install telemetry.</p>
      <div className="row actions">
        <button type="button" data-focus onClick={close}>Cancel</button>
        <button type="button" className="primary" onClick={() => send.mutate(preview.data)}>Send report once</button>
      </div>
    </>}
    {send.isPending && <p role="status">Sending report…</p>}
    {send.isError && <p role="alert">We couldn’t confirm delivery. Agora won’t retry automatically.</p>}
    {send.isSuccess && <p role="status">Thanks! Your report was received.</p>}
    {(preview.isError || send.isError || send.isSuccess) && <div className="row actions"><button type="button" onClick={close}>Done</button></div>}
  </Dialog>;
}
