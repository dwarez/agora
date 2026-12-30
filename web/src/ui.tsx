import { createContext, useContext, useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { ApiError, type Incident } from './api';
import { AlertTriangle, Check, ChevronDown, Copy, X, type LucideIcon } from 'lucide-react';

export function submit(run: () => void) {
  return (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    run();
  };
}

export function Brand() {
  return <div className="brand"><img alt="" src="/agora.svg" width="36" height="36" />Agora</div>;
}

export function Header({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="row between"><h1>{title}</h1>{children}</div>;
}

export function Empty({ icon: Icon, title, children }: { icon: LucideIcon; title: string; children?: ReactNode }) {
  return <div className="empty">
    <Icon aria-hidden="true" />
    <h2>{title}</h2>
    {children && <div>{children}</div>}
  </div>;
}

export const ReportContext = createContext<((incident: Incident) => void) | null>(null);

export function Failure({ error, retry }: { error: Error | null; retry?: () => void }) {
  const report = useContext(ReportContext);
  if (!error) return null;
  return <div role="alert" className="notice error row">
    <AlertTriangle aria-hidden="true" /><span className="grow">{error.message}</span>
    {retry && <button type="button" onClick={retry}>Retry</button>}
    {report && <button type="button" onClick={() => report(error instanceof ApiError
      ? { code: error.code, diagnostic: error.diagnostic } : { code: 'dashboard' })}>Report an error</button>}
  </div>;
}

export function More({ result }: { result: {
  hasNextPage: boolean;
  isFetching: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: () => void;
} }) {
  if (!result.hasNextPage) return null;
  return <button className="more" disabled={result.isFetching} onClick={() => result.fetchNextPage()}>
    <ChevronDown />{result.isFetchingNextPage ? 'Loading…' : 'Load older'}
  </button>;
}

const dateFormat = new Intl.DateTimeFormat(undefined, {
  month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
});
export function Time({ at }: { at: number }) {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return <span>{at} ms</span>;
  return <time dateTime={date.toISOString()} title={date.toString()}>{dateFormat.format(date)}</time>;
}

export function CopyButton({ value, label, show }: { value: string; label: string; show?: boolean }) {
  const [result, setResult] = useState<'copied' | 'failed'>();
  useEffect(() => {
    if (!result) return;
    const timer = window.setTimeout(() => setResult(undefined), 2200);
    return () => clearTimeout(timer);
  }, [result]);
  const description = result === 'copied' ? 'Copied' : result === 'failed' ? 'Copy failed' : `Copy ${label}`;
  return <button type="button" className={show ? 'small' : 'icon quiet'} title={description} aria-label={description}
    onClick={async () => {
      try {
        await navigator.clipboard.writeText(value);
        setResult('copied');
      } catch {
        setResult('failed');
      }
    }}>
    {result === 'copied' ? <Check className="success" /> : result === 'failed' ? <X className="danger" /> : <Copy />}
    <span aria-live="polite" className={show ? undefined : 'sr'}>{description}</span>
  </button>;
}

export function Dialog({ title, close, children, busy = false, wide = false }: {
  title: string;
  close: () => void;
  children: ReactNode;
  busy?: boolean;
  wide?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    dialog.querySelector<HTMLElement>('[data-focus]')?.focus();
    return () => dialog.close();
  }, []);
  return <dialog ref={ref} aria-labelledby={id} className={wide ? 'wide' : undefined}
    onCancel={event => {
      event.preventDefault();
      if (!busy) close();
    }}>
    <div className="row between dialog-title">
      <h2 id={id}>{title}</h2>
      <button className="icon quiet" aria-label="Close" type="button" disabled={busy} onClick={close}><X /></button>
    </div>
    <div className="pad stack">{children}</div>
  </dialog>;
}

export function Actions({ close, busy, children, danger }: {
  close: () => void;
  busy: boolean;
  children: ReactNode;
  danger?: boolean;
}) {
  return <div className="row actions">
    <button type="button" disabled={busy} onClick={close}>Cancel</button>
    <button className={danger ? 'destructive' : 'primary'} type="submit" disabled={busy}>
      {busy ? 'Working…' : children}
    </button>
  </div>;
}
