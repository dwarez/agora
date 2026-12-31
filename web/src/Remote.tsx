import { useEffect, useMemo, useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { QrCode } from 'lucide-react';
import { QRCodeSVG } from 'qrcode.react';
import type { Client, RemoteCommand, RemoteDevice, RemoteInvite, RemoteSession } from './api';
import { CopyButton, Dialog, Failure, Time } from './ui';

function Setup() {
  return <>
    <h2>Remote access is off</h2>
    <p>To follow or steer live agent sessions from another browser, connect a private Docker Space in your personal Hugging Face account. Creating it requires a paid plan. CPU Basic has no hourly hardware charge.</p>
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

function Access({ device, busy, run, sessions, ready, cancel }: Controls & { sessions: RemoteSession[]; ready: boolean; cancel?: () => void }) {
  const [verified, setVerified] = useState(false);
  const [duration, setDuration] = useState(device.pending ? '24' : 'keep');
  const [selection, setSelection] = useState(() => new Map(
    device.grants.filter(g => sessions.some(s => s.session === g.session))
      .map(({session, steer, history}) => [session, {steer, history}] as const)
  ));
  const threads = useMemo(() => {
    const groups = new Map<string, RemoteSession[]>();
    for (const item of sessions) {
      const group = groups.get(item.thread);
      if (group) group.push(item);
      else groups.set(item.thread, [item]);
    }
    return Array.from(groups);
  }, [sessions]);
  function select(session: string, history?: boolean, steer = selection.get(session)?.steer ?? false) {
    const next = new Map(selection);
    if (history === undefined) next.delete(session);
    else next.set(session, { history, steer });
    setSelection(next);
  }
  const changed = Array.from(selection).some(([id, access]) => !sessions.some(item =>
    item.session === id && (!access.history || item.historyAvailable)));
  const canApprove = ready && !busy && (!device.pending || (verified && /^\d{6}$/.test(device.check))) && selection.size > 0 && !changed;
  return <section className="stack panel pad" data-device={device.id} aria-label={device.pending ? 'Pairing request' : 'Edit browser access'}>
    <div className="row between">
      <h2>{device.pending ? 'Pair' : 'Access for'} <bdi>{device.name}</bdi>{device.pending && '?'}</h2>
      {device.pending && device.expires !== null && <span className="meta">Request expires <Time at={device.expires} /></span>}
    </div>
    {device.pending ? <label className="choice">
      <input type="checkbox" data-testid="remote-confirm" checked={verified} disabled={busy}
        onChange={event => setVerified(event.target.checked)} />
      <span>I see <code className="remote-check" data-testid="remote-check">{device.check}</code> on the other screen. Reject the request if the digits don’t match.</span>
    </label> : <p>Saving replaces this browser’s shared sessions. Disconnected sessions will be removed.</p>}
    <p>Choose what this browser can read in up to four sessions. <strong>Conversation</strong> includes the current task label and earlier and new prompts and answers, even from before you linked the agent. <strong>New answers only</strong> starts empty and never shows your terminal prompts or task labels. Both can contain secrets.</p>
    {threads.length === 0 && <p className="notice">No linked sessions are reporting activity. Run <code>agora omp-install</code> or <code>agora pi-install</code> locally and reload a linked session.</p>}
    {threads.map(([thread, items]) => <section key={thread} className="stack" data-thread={thread}>
      <strong>{items[0].title}</strong>
      {items.map(({ session, name, historyAvailable }) => {
        const access = selection.get(session);
        const disabled = busy || (selection.size >= 4 && !access);
        return <div key={session} className="stack panel pad" data-session={session}>
          <div className="row between">
            <strong>{name}</strong>
            <label className="row"><input type="checkbox" data-testid="remote-steer" aria-label={`Allow steering ${name}`}
              disabled={busy || !access} checked={!!access?.steer}
              onChange={event => select(session, access?.history, event.target.checked)} />Allow steering</label>
          </div>
          {access?.history && access.steer && <p className="hint">This browser can also rename the session, list available models, switch providers and compact context. Your provider may charge for this.</p>}
          <div className="row" role="radiogroup" aria-label={`Share ${name}`}>
            <label className="choice"><input type="radio" name={`${device.id}-${session}`} data-testid="remote-history"
              disabled={disabled || !historyAvailable} checked={access?.history === true}
              onChange={() => select(session, true)} />Conversation</label>
            <label className="choice"><input type="radio" name={`${device.id}-${session}`} data-testid="remote-view"
              disabled={disabled} checked={access?.history === false}
              onChange={() => select(session, false)} />New answers only</label>
            <label className="choice"><input type="radio" name={`${device.id}-${session}`} disabled={busy} checked={!access}
              onChange={() => select(session)} />Don’t share</label>
          </div>
          {!historyAvailable && <span className="hint">Update the Agora extension and run /reload in the agent to share the conversation.</span>}
        </div>;
      })}
    </section>)}
    {changed && <div role="alert" className="notice row">A selected session is no longer live.
      <button onClick={() => setSelection(new Map())}>Reset selection</button>
    </div>}
    <div className="row">
      <label className="row">Browser access
        <select className="compact" data-testid="remote-duration" disabled={busy || device.expires === null} value={duration}
          onChange={event => setDuration(event.target.value)}>
          {device.pending ? <>
            <option value={1}>1 hour</option>
            <option value={24}>24 hours</option>
            <option value={168}>7 days</option>
            <option value={720}>30 days</option>
          </> : <option value="keep">{device.expires === null ? 'Until revoked' : 'Keep current expiry'}</option>}
          {device.expires !== null && <option value="persistent">Until revoked</option>}
        </select>
      </label>
      <span className="hint">{duration === 'persistent' || device.expires === null
        ? 'Only use on a trusted device. Anyone using this browser can reconnect until you revoke it.'
        : 'The same browser reconnects automatically until access expires.'}</span>
    </div>
    <p>Shared sessions include cost, time and token usage. Choose Conversation and Allow steering to answer the agent’s questions from this browser.</p>
    <p className="notice warning">Steering can start turns, use the agent’s tools and file permissions, and incur provider costs outside Agora’s budget. Tool approvals and plan reviews stay local.</p>
    <div className="row actions">
      {cancel ? <button disabled={busy} onClick={cancel}>Cancel</button> :
        <button data-testid="remote-reject" disabled={busy} onClick={() => run({ action: 'revoke', id: device.id })}>Reject</button>}
      <button className="primary" data-testid="remote-approve" disabled={!canApprove} onClick={() => run({
        action: device.pending ? 'approve' : 'replace', id: device.id,
        hours: device.pending && duration !== 'persistent' ? Number(duration) : undefined,
        persistent: duration === 'persistent', grants: Array.from(selection, ([session, access]) => ({ session, ...access })),
      })}>{device.pending ? 'Approve browser' : 'Save access'}</button>
    </div>
  </section>;
}

function Browser({ device, busy, run, sessions, edit }: Controls & { sessions: RemoteSession[]; edit: () => void }) {
  return <article className="stack panel pad" data-device={device.id}>
    <div className="row between">
      <strong><bdi>{device.name}</bdi></strong>
      <div className="row">
        <button data-testid="remote-edit" disabled={busy} onClick={edit}>Edit access</button>
        <button className="danger" data-testid="remote-revoke" disabled={busy} onClick={() => run({ action: 'revoke', id: device.id })}>Revoke</button>
      </div>
    </div>
    <div className="row meta">
      <span>Last seen {device.lastSeen ? <Time at={device.lastSeen} /> : 'never'}</span>
      <span>{device.expires === null ? 'Until revoked' : <>Expires <Time at={device.expires} /></>}</span>
    </div>
    {device.grants.map(grant => {
      const session = sessions.find(s => s.session === grant.session);
      return <div className="stack" key={grant.session} data-session={grant.session}>
        <div className="row">
          <strong>{grant.title} / {grant.name}</strong>
          <span className="tag">{grant.history ? 'Conversation' : 'New answers only'}</span>
          {grant.steer && <span className="tag warning">{grant.history ? 'Can steer and answer' : 'Can steer'}</span>}
        </div>
        {session?.historyAvailable || grant.history ? <div className="row between">
          <span className="hint">{grant.history ? 'Stopping history keeps new answers and steering permissions unchanged.' :
            'Sharing includes your earlier prompts and answers, which may contain secrets.'}
            {grant.steer && ' With conversation access this browser can also answer questions.'}</span>
          <button data-testid="remote-change-history" disabled={busy}
            onClick={() => run({ action: 'history', id: device.id, session: grant.session, history: !grant.history })}>
            {grant.history ? 'Stop sharing history' : 'Share conversation'}
          </button>
        </div> : <span className="hint">{session ? 'Update the Agora extension and reload the agent for history.' : 'Session disconnected.'}</span>}
      </div>;
    })}
  </article>;
}

export function Remote({ api, close }: { api: Client; close: () => void }) {
  const status = useQuery({
    queryKey: ['remote'], queryFn: ({ signal }) => api.remoteStatus(signal),
    refetchInterval: 2000, refetchIntervalInBackground: true,
  });
  const { data } = status;
  const [invite, setInvite] = useState<(RemoteInvite & { url: string })>();
  const [editing, setEditing] = useState<string>();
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
      if (input.action === 'replace' || input.action === 'disable') setEditing(undefined);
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
      {pending.map(device => <Access key={`${device.id}:${device.check}`} device={device} sessions={data.sessions}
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
      {paired.map(device => editing === device.id
        ? <Access key={device.id} device={device} sessions={data.sessions} busy={busy} ready={ready} run={command.mutate} cancel={() => setEditing(undefined)} />
        : <Browser key={device.id} device={device} sessions={data.sessions} busy={busy} run={command.mutate} edit={() => setEditing(device.id)} />)}
      <p>Pairings are encrypted on this computer. The same browser reconnects after a restart. If the agent was closed, use Edit access to share its new session without pairing again. Revoking access can’t undo work already started.</p>
      <div className="row between">
        <span className="hint">Turn off access for all browsers without stopping local work.</span>
        <button className="danger" disabled={busy} data-testid="remote-disable" onClick={() => command.mutate({ action: 'disable' })}>Disable Remote</button>
      </div>
    </>}
  </Dialog>;
}
