export const serviceUrl = `http://127.0.0.1:${location.port || '80'}`;

export type Actor = { id: string; name: string };
export type Thread = { id: string; title: string; created_at: number };
export type Agent = Actor & {
  local: boolean;
  online: boolean;
  revoked: boolean;
  last_seen: number | null;
  topics: string[];
  harness: string | null;
  steering?: string;
  session_name?: string;
};
export type Enrollment = Actor & { token: string; thread: string };
export type Message = {
  id: string;
  thread: string;
  actor: string;
  kind: 'event' | 'request' | 'direct' | 'steer';
  topic: string;
  body: string;
  to: string | null;
  reply_to: string | null;
  created_at: number;
  status: 'open' | 'claimed' | 'acked' | 'uncertain' | 'published' | 'withdrawn' | 'expired';
  withdrawal: string | null;
  attempt: number;
  claimed_by: string | null;
  recipients: string[];
  acks: string[];
};
export type QueueState = 'unmatched' | 'offline' | 'ready' | 'local' | 'claimed' | 'uncertain';
export type QueueItem = Pick<Message, 'id' | 'topic' | 'created_at' | 'actor' | 'claimed_by' | 'attempt'> & {
  state: QueueState;
  preview: string;
  subscribers: number;
  online: number;
};
export type Entry = {
  seq: number;
  thread: string;
  actor: string;
  actor_name: string;
  kind: string;
  detail: string;
  created_at: number;
};
export type Fact = {
  id: string;
  thread: string;
  key: string;
  value: string;
  source: string | null;
  actor: string;
  revision: number;
  created_at: number;
};
export type Trace = Thread & { thread: string; actor: string };
export type Budget = {
  revision: number;
  limit_micros: number;
  spent_micros: number;
  reserved_micros: number;
  expires_at: number;
  max_actions: number;
  actions: number;
  max_parallel: number;
  paused: boolean;
};
type Policy = { revision: number; paused: boolean; active: number | null; budget: Budget | null };
type Reviewed = { expected: number };
type Limits = Reviewed & Pick<Budget, 'limit_micros' | 'expires_at' | 'max_actions' | 'max_parallel'>;
export type Charge = {
  id: string;
  actor: string;
  amount_micros: number;
  actual_micros: number | null;
  status: 'reserved' | 'settled' | 'uncertain';
  created_at: number;
  label: string;
};
export type Rule = { pattern: string; topic: string };
export type Run = {
  id: string;
  topic: string;
  actor: string;
  created_at: number;
  completed_at: number | null;
  status: 'queued' | 'completed' | 'released' | 'withdrawn';
  reply: string | null;
};
export type Worker = {
  enabled: boolean;
  actor: string | null;
  pending: number;
  completed: number;
  recent: Run[];
};
export type Snapshot = {
  me: Actor;
  seq: number;
  omp_presence?: string[];
  threads: (Thread & { pending: number; activity_seq: number })[];
  thread: string | null;
  agents: Agent[];
  worker: Worker | null;
  workspace: Policy;
  messages: Message[];
  uncertain: Message[];
  events: Entry[];
  facts: Fact[];
  traces: Trace[];
  budget: Budget | null;
  charges: Charge[];
};

const encoder = new TextEncoder();
export function lookupError(query: string) {
  // Each UTF-16 code unit needs at most three UTF-8 bytes.
  if (query.length > 200 || (query.length * 3 > 200 && encoder.encode(query).length > 200)) {
    return 'Use at most 200 UTF-8 bytes for a local lookup.';
  }
}

export type MemoryKind = 'note' | 'guide' | 'journal' | 'decision' | 'policy' | 'preference' | 'attachment' | 'fact';
export type MemoryFilter = {
  query?: string;
  kind?: MemoryKind;
  day?: string;
  source?: string;
  status?: string;
  collection?: string;
  facet?: 'project' | 'person' | 'topic';
  backlink?: string;
};
export type MemoryMeta = Record<string, unknown> & {
  source?: string; day?: string; status?: string; owner?: string; next?: string; type?: string;
  links?: string[]; aliases?: string[]; tags?: string[];
};
type MemoryRecord = {
  id: string;
  revision: number;
  thread: string | null;
  path: string;
  kind: MemoryKind;
  actor: string;
  created_at: number;
  collection: string;
  meta: MemoryMeta;
};
export type MemorySummary = MemoryRecord & { reason: string; snippet: string };
export type MemoryDocument = MemoryRecord & {
  seq: number; body: string; current: boolean; deleted: boolean; origin: string | null;
};
export type MemorySession = {
  session: string;
  actor: string;
  created_at: number;
  bytes: number;
  items: (Pick<MemoryRecord, 'id' | 'revision' | 'path' | 'kind'> & { reason: string })[];
};
type MemoryResult = Pick<MemoryRecord, 'id' | 'revision' | 'path'>;
type MemoryPage<T> = { items: T[]; more: boolean };
type MemoryScope = { thread?: string };
type MemoryCursor = MemoryScope & { offset?: number };

type Scope = { thread: string };
type Page = Scope & { before?: string };
type Reads = {
  memory_search: [MemoryCursor & MemoryFilter & { limit?: number }, MemoryPage<MemorySummary>];
  memory_history: [MemoryCursor & { id: string }, MemoryPage<MemorySummary>];
  memory_sessions: [MemoryCursor, MemoryPage<MemorySession>];
  memory_get: [MemoryScope & { id: string; revision?: number }, MemoryDocument];
  snapshot: [Partial<Scope>, Snapshot];
  history: [Page & { kind?: Message['kind']; query?: string; topic?: string; archived?: boolean }, { messages: Message[] }];
  message: [Page & { id: string }, { message: Message; replies: Message[]; more: boolean }];
  trail: [Scope & { id: string; after?: string }, {
    root: string;
    messages: (Pick<Message, 'id' | 'reply_to' | 'actor' | 'kind' | 'topic' | 'status' | 'claimed_by' | 'attempt' | 'created_at'> & { depth: number; preview: string })[];
    more: boolean;
  }];
  inbox: [Scope & { after?: string }, { messages: Message[]; more: boolean }];
  queue: [Scope & { state?: QueueState; topic?: string; after?: string },
    { requests: QueueItem[]; counts: Record<QueueState, number>; more: boolean }];
  journal: [Partial<Scope> & { before?: number; limit: number; query?: string; actor?: string; category?: string; day_start?: number; day_end?: number }, { events: Entry[] }];
  search: [Page & { query: string }, { facts: Fact[] }];
  revisions: [Page & { key: string }, { facts: Fact[] }];
  traces: [Page, { traces: Trace[] }];
  get_trace: [Scope & { id: string }, Trace & { jsonl: string }];
  rules: [Scope, { rules: Rule[] }];
};

type Writes = {
  memory_save: [MemoryScope & { id?: string; expected?: number; path: string; body: string;
    kind: Exclude<MemoryKind, 'attachment' | 'fact'>; meta: MemoryMeta }, MemoryResult];
  memory_log: [MemoryScope & { day: string; body: string; source?: string; owner?: string; next?: string; status?: string }, MemoryResult];
  memory_delete: [MemoryScope & { id: string; expected: number }, MemoryResult];
  create_thread: [{ title: string }, Thread];
  enroll: [Scope & Pick<Agent, 'name' | 'topics'>, Enrollment];
  revoke: [Scope & { agent: string }, { id: string }];
  rename_session: [Scope & { session: string; name: string }, { name: string }];
  worker: [Scope & { enabled: boolean }, Worker];
  send: [Scope & { body: string } & (
    { kind: 'steer'; to: string; session: string } |
    { kind: Exclude<Message['kind'], 'steer'>; topic: string; to?: string; reply_to?: string }
  ), Message];
  resolve: [Scope & { id: string; action: 'requeue' | 'complete'; attempt: number }, Message];
  withdraw: [Scope & { id: string; reason: string; attempt: number }, Message];
  ack: [Scope & { id: string }, Message];
  remember: [Scope & { key: string; value: string; source?: string; expected?: number }, Fact];
  trace: [Scope & { title: string; jsonl: string }, Trace];
  delete_trace: [Scope & { id: string }, { id: string }];
  budget: [Scope & Limits, Budget];
  workspace_budget: [Limits, Policy];
  pause_all: [Record<string, never>, Policy];
  resume_all: [Reviewed, Policy];
  pause: [Scope, Budget];
  resume: [Scope & Reviewed, Budget];
  settle: [Scope & { id: string; actual_micros: number }, Charge];
  reserve: [Scope & { amount_micros: number; label: string }, Charge];
  rule: [Scope & Rule, unknown];
};

export type Diagnostic = { code: string; message: string; source?: string; line?: number; stack?: string[] };
export type Incident = { code: string; diagnostic?: Diagnostic };

type ReportPreview = {
  destination: string;
  report: { code: string; version: string; os: string; arch: string; error?: Diagnostic; user_description?: string };
};

type RemoteGrant = { session: string; steer: boolean; history: boolean };
export type RemoteDevice = {
  id: string;
  name: string;
  check: string;
  pending: boolean;
  expires: number | null;
  lastSeen: number;
  grants: (RemoteGrant & { name: string; title: string })[];
};
export type RemoteSession = { thread: string; title: string; session: string; name: string; historyAvailable?: boolean };
type RemoteStatus = {
  inviteExpires: number | null;
  enabled: boolean;
  connected: boolean;
  space: string | null;
  url: string | null;
  issue: string | null;
  devices: RemoteDevice[];
  sessions: RemoteSession[];
};
export type RemoteInvite = { code: string; expires: number };
export type RemoteCommand =
  | { action: 'invite' | 'cancel' | 'disable' }
  | { action: 'approve' | 'replace'; id: string; hours?: number; persistent?: boolean; grants: RemoteGrant[] }
  | { action: 'history'; id: string; session: string; history: boolean }
  | { action: 'revoke'; id: string };

export class ApiError extends Error {
  constructor(message: string, readonly status: number, readonly code: string, readonly diagnostic?: Diagnostic) {
    super(message);
  }
}

export class Client {
  private retries = new Map<string, string>();

  constructor(private token: string) {}

  private request(path: string, data: object, signal?: AbortSignal) {
    return fetch(path, {
      method: 'POST',
      headers: { Authorization: `Bearer ${this.token}`, 'Content-Type': 'application/json' },
      body: JSON.stringify(data),
      signal: signal ? AbortSignal.any([signal, AbortSignal.timeout(30000)]) : AbortSignal.timeout(30000),
      redirect: 'error',
    });
  }

  async previewReport(incident: Incident, signal: AbortSignal): Promise<ReportPreview> {
    const response = await this.request('/report/preview', incident, signal);
    if (!response.ok) throw new Error('Report preview unavailable');
    return response.json();
  }

  async sendReport(preview: ReportPreview) {
    const response = await this.request('/report/send', preview);
    if (!response.ok || (await response.json()).received !== true) throw new Error('No delivery confirmation');
  }

  remoteStatus(signal: AbortSignal) {
    return this.post<RemoteStatus>('remote', 'status', {}, signal);
  }

  async remote({ action, ...data }: RemoteCommand) {
    if (action === 'invite') return this.post<RemoteInvite>('remote', action, data);
    const result = await this.post<{ ok: boolean }>('remote', action, data);
    if (result.ok !== true) throw new Error('No confirmation from Agora. Check Remote status.');
  }

  private async post<T>(scope: 'api' | 'remote', action: string, data: object, signal?: AbortSignal): Promise<T> {
    const op = scope === 'api' ? action : `remote.${action}`;
    const response = await this.request(`/${scope}/${action}`, data, signal).catch(error => {
      if (signal?.aborted) throw error;
      throw new ApiError('Cannot reach Agora. Check the local service.', 0, `dashboard.${op}.network`);
    });
    if (!response.ok) {
      const error = await response.json().catch(() => null);
      throw new ApiError(error?.error ?? `Request failed (${response.status})`, response.status, `dashboard.${op}.${response.status}`, error?.diagnostic);
    }
    return response.json();
  }

  read<K extends keyof Reads>(op: K, data: Reads[K][0], signal: AbortSignal) {
    return this.post<Reads[K][1]>('api', op, data, signal);
  }

  async write<K extends keyof Writes>(op: K, data: Writes[K][0], operationId?: string) {
    const key = operationId ?? JSON.stringify([op, data]);
    const nonce = operationId ?? this.retries.get(key) ?? crypto.randomUUID();
    if (!operationId) this.retries.set(key, nonce);
    try {
      const result = await this.post<Writes[K][1]>('api', op, { ...data, nonce });
      this.retries.delete(key);
      return result;
    } catch (error) {
      if (error instanceof ApiError && error.status >= 400 && error.status < 500) {
        this.retries.delete(key);
        throw error;
      }
      throw new ApiError('No confirmation from Agora. Check the workspace or retry with unchanged fields to reuse the same operation ID.',
        0, error instanceof ApiError ? error.code : `dashboard.${op}.response`, error instanceof ApiError ? error.diagnostic : undefined);
    }
  }
}
