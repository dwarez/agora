import { useEffect, useMemo, useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { QrCode } from 'lucide-react';
import { QRCodeSVG } from 'qrcode.react';
import type { Client, RemoteCommand, RemoteDevice, RemoteInvite, RemoteSession } from './api';
import { CopyButton, Dialog, Failure, Time } from './ui';

function Setup() {
  return <>
    <h2>Remote access is off</h2>
    <p>To follow or steer live omp sessions from another browser, connect a private Docker Space in your personal Hugging Face account. Creating it requires a paid plan. CPU Basic has no hourly hardware charge.</p>
    <p>1. Install the current <code>hf</code> CLI and run <code>hf auth login</code> as the user running the local Agora service.</p>
    <p>2. In a terminal on this computer, run:</p>
    <div className="row"><code>agora remote setup</code><CopyButton label="setup command" value="agora remote setup" /></div>
    <p>3. Review the Space and cost before opting in. Remote is separate from HF backups, trace uploads and telemetry. This dialog updates automatically.</p>
  </>;
}

function Pairing({ url, invite }: { url: string; invite: RemoteInvite }) {
  return <div className="remote-pairing panel pad">
    <QRCodeSVG value={`${url}#pair=${invite.code}`} size={192} marginSize={4} title="Pair another browser" data-testid="remote-qr" />
    <div className="stack">
      <p>Scan with your phone camera or open the Space link in the other browser. Sign in to Hugging Face. The Hub may not pass the code to the app. If prompted, paste the pairing code below, never an owner or HF token.</p>
      <label>Pairing code
        <textarea readOnly rows={2} spellCheck={false} data-testid="remote-code" value={invite.code} onFocus={event => event.target.select()} />
      </label>
      <div className="row between"><CopyButton label="pairing code" value={invite.code} show />
        <span className="meta">One use, expires <Time at={invite.expires} /></span>
      </div>
      <span className="hint">Closing this dialog hides the code but doesn’t cancel the invite.</span>
    </div>
  </div>;
}

type Controls = { device: RemoteDevice; busy: boolean; run: (command: RemoteCommand) => void };

function Pending({ device, busy, run, sessions, ready }: Controls & { sessions: RemoteSession[]; ready: boolean }) {
  const [verified, setVerified] = useState(false);
  const [selection, setSelection] = useState(() => new Map<string, { steer: boolean; history: boolean }>());
  const threads = useMemo(() => {
    const groups = new Map<string, RemoteSession[]>();
    for (const item of sessions) {
      const group = groups.get(item.thread);
      if (group) group.push(item);
      else groups.set(item.thread, [item]);
    }
    return Array.from(groups);
  }, [sessions]);
  function select(session: string, access?: { steer?: boolean; history?: boolean }) {
    const next = new Map(selection);
    if (!access) next.delete(session);
    else next.set(session, { steer: false, history: false, ...selection.get(session), ...access });
    setSelection(next);
  }
  const changed = Array.from(selection).some(([id, access]) => !sessions.some(item =>
    item.session === id && (!access.history || item.historyAvailable)));
  const canApprove = ready && !busy && verified && /^\d{6}$/.test(device.check) && selection.size > 0 && !changed;
  return <section className="stack panel pad" data-device={device.id} aria-label="Pairing request">
    <div className="row between">
      <h2>Pair <bdi>{device.name}</bdi>?</h2>
      <span className="meta">Request expires <Time at={device.expires} /></span>
    </div>
    <label className="choice">
      <input type="checkbox" data-testid="remote-confirm" checked={verified} disabled={busy}
        onChange={event => setVerified(event.target.checked)} />
      <span>I see <code className="remote-check" data-testid="remote-check">{device.check}</code> on the other screen. Reject the request if the digits don’t match.</span>
    </label>
    <p>Choose up to four live sessions. By default the browser sees activity and new answers only. Sharing conversation history also shows your prompts and earlier answers, including text from before you linked the session. Both can contain secrets.</p>
    {threads.length === 0 && <p className="notice">No linked sessions are reporting activity. Run <code>agora omp-install</code> locally and reload a linked omp session.</p>}
    {threads.map(([thread, items]) => <section key={thread} className="stack" data-thread={thread}>
      <strong>{items[0].title}</strong>
      {items.map(({ session, name, historyAvailable }) => <div key={session} className="row between" data-session={session}>
        <label className="row"><input type="checkbox" data-testid="remote-view"
          disabled={busy || (selection.size >= 4 && !selection.has(session))} checked={selection.has(session)}
          onChange={event => select(session, event.target.checked ? {} : undefined)} />
          Share {name}
        </label>
        {historyAvailable ? <label className="row"><input type="checkbox" data-testid="remote-history" aria-label={`Share conversation history for ${name}`}
          disabled={busy || !selection.has(session)} checked={!!selection.get(session)?.history}
          onChange={event => select(session, { history: event.target.checked })} />Share conversation history</label>
          : <span className="hint">Update and reload omp for history.</span>}
        <label className="row"><input type="checkbox" data-testid="remote-steer" aria-label={`Allow steering ${name}`}
          disabled={busy || !selection.has(session)} checked={!!selection.get(session)?.steer}
          onChange={event => select(session, { steer: event.target.checked })} />Allow steering</label>
      </div>)}
    </section>)}
    {changed && <div role="alert" className="notice row">A selected session is no longer live.
      <button onClick={() => setSelection(new Map())}>Reset selection</button>
    </div>}
    <p className="notice warning">Steering is like typing into the agent. This browser can start turns, use the agent’s tools and file permissions, and incur provider costs outside Agora’s budget. Approvals stay local.</p>
    <div className="row actions">
      <button data-testid="remote-reject" disabled={busy} onClick={() => run({ action: 'revoke', id: device.id })}>Reject</button>
      <button className="primary" data-testid="remote-approve" disabled={!canApprove} onClick={() => run({
        action: 'approve', id: device.id, grants: Array.from(selection, ([session, access]) => ({ session, ...access })),
      })}>Approve browser</button>
    </div>
  </section>;
}

function Browser({ device, busy, run }: Controls) {
  return <article className="stack panel pad" data-device={device.id}>
    <div className="row between">
      <strong><bdi>{device.name}</bdi></strong>
      <button className="danger" data-testid="remote-revoke" disabled={busy} onClick={() => run({ action: 'revoke', id: device.id })}>Revoke</button>
    </div>
    <div className="row meta">
      <span>Last seen {device.lastSeen ? <Time at={device.lastSeen} /> : 'never'}</span>
      <span>Expires <Time at={device.expires} /></span>
    </div>
    {device.grants.map(grant => <div className="row" key={grant.session} data-session={grant.session}>
      <span className={grant.steer ? 'tag warning' : 'tag'}>{grant.steer ? 'View and steer' : 'View only'}</span>
      {grant.history && <span className="tag">Conversation history</span>}
      <span>{grant.title} / {grant.name}</span>
    </div>)}
  </article>;
}

export function Remote({ api, close }: { api: Client; close: () => void }) {
  const status = useQuery({
    queryKey: ['remote'], queryFn: ({ signal }) => api.remoteStatus(signal),
    refetchInterval: 2000, refetchIntervalInBackground: true,
  });
  const { data } = status;
  const [invite, setInvite] = useState<(RemoteInvite & { url: string })>();
  const url = data?.space && /^[\w-]+\/[\w.-]+$/.test(data.space) && data.url === `https://huggingface.co/spaces/${data.space}`
    ? data.url : null;
  const ready = !!url && !status.error && !!data?.connected && !data.issue;
  const pending = data?.devices.filter(device => device.pending) ?? [];
  const paired = data?.devices.filter(device => !device.pending) ?? [];
  const full = paired.length >= 8;
  const command = useMutation({
    mutationFn: (input: RemoteCommand) => api.remote(input),
    onSuccess: (result, input) => {
      if (result && url) setInvite({ ...result, url });
      if (input.action === 'cancel' || input.action === 'disable') setInvite(undefined);
    },
    onSettled: async () => { await status.refetch(); },
  });
  const busy = command.isPending;
  useEffect(() => {
    if (!invite) return;
    if (!data?.enabled || invite.url !== url || pending.length) {
      setInvite(undefined);
      return;
    }
    const timer = window.setTimeout(() => setInvite(undefined), invite.expires - Date.now());
    return () => window.clearTimeout(timer);
  }, [invite, url, data?.enabled, pending.length]);

  return <Dialog wide title="Remote access" close={close} busy={busy}>
    {status.isPending && <p role="status">Checking Remote…</p>}
    <Failure error={status.error} retry={() => status.refetch()} />
    <Failure error={command.error} />
    {data?.issue && <p role="alert" className="notice warning">{data.issue}</p>}
    {data && !data.enabled && <Setup />}
    {data?.enabled && <>
      <div className="row between">
        <span role="status" className={ready ? 'success' : 'warning'}>{ready ? 'Connected' : 'Not connected'}</span>
        {url ? <div className="row">
          <a className="remote-link" data-testid="remote-link" href={url} target="_blank" rel="noopener noreferrer">{url}</a>
          <CopyButton label="Space link" value={url} />
        </div> : <span className="warning">Private Space link unavailable</span>}
      </div>
      <p>Keep this computer awake and online. Hugging Face can see traffic metadata. Only pair with a Space you trust: it serves the app and could read or act on what you share if modified.</p>
      {full && <p className="warning">Eight browsers paired. Revoke one before pairing another.</p>}
      {pending.map(device => <Pending key={`${device.id}:${device.check}`} device={device} sessions={data.sessions}
        ready={ready && !full} busy={busy} run={command.mutate} />)}
      {!pending.length && <>
        {invite && ready && invite.url === url && <Pairing url={url} invite={invite} />}
        <div className="row">
          {!invite && <button className="primary" disabled={busy || !ready || full} data-testid="remote-invite"
            onClick={() => command.mutate({ action: 'invite' })}><QrCode />Pair a browser</button>}
          {(invite || data.inviteExpires) && <button disabled={busy} data-testid="remote-cancel" onClick={() => command.mutate({ action: 'cancel' })}>Cancel invite</button>}
          {command.isSuccess && command.variables.action === 'cancel' && <span role="status">Invite canceled.</span>}
        </div>
      </>}
      <h2>Paired browsers</h2>
      {!paired.length && <p>No paired browsers.</p>}
      {paired.map(device => <Browser key={device.id} device={device} busy={busy} run={command.mutate} />)}
      <p>Access lasts up to 24 hours or until the local service restarts. Revoking a browser or turning off Remote blocks future access but can’t undo work already started.</p>
      <div className="row between">
        <span className="hint">Turn off access for all browsers without stopping local work.</span>
        <button className="danger" disabled={busy} data-testid="remote-disable" onClick={() => command.mutate({ action: 'disable' })}>Disable Remote</button>
      </div>
    </>}
  </Dialog>;
}
