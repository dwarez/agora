import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, Check, CheckCheck, RefreshCw } from 'lucide-react';
import type { ReviewItem } from './api';
import { dollars } from './Spending';
import { Empty, Failure, Header, Time } from './ui';
import { useCommand, useSpace } from './workspace';

type Jump = (thread: string, page: 'Messages' | 'Inbox' | 'Budget' | 'Knowledge' | 'Journal' | 'Agents', message?: string) => void;

function Card({ item, jump, busy, reviewed }: {
  item: ReviewItem; jump: Jump; busy: boolean; reviewed: () => void;
}) {
  const { api } = useSpace();
  const { id, title, through, budget, inbox, uncertain, unsettled, waiting, claimed, queued } = item;
  const mark = useCommand(() => api.write('reviewed', { thread: id, through }), reviewed);
  const done = !item.changes;
  const open = (page: Parameters<Jump>[1]) => () => jump(id, page);
  return <article className="panel pad stack">
    <div className="row between">
      <h2>{title}</h2>
      <div className="row meta">
        {done ? <span className="row success"><CheckCheck />Reviewed</span> : <strong>{item.changes} new {item.changes === 1 ? 'entry' : 'entries'}</strong>}
        {item.latest_at && <Time at={item.latest_at} />}
      </div>
    </div>
    {(!!uncertain || !!unsettled || !!item.skipped) && <div className="row">
      {!!uncertain && <button className="warning" onClick={open('Inbox')}>Uncertain requests: {uncertain}<ArrowRight /></button>}
      {!!unsettled && <button className="warning" onClick={open('Budget')}>Check charges: {unsettled}<ArrowRight /></button>}
      {!!item.skipped && <button className="warning" onClick={open('Journal')}>Skipped routes: {item.skipped}<ArrowRight /></button>}
    </div>}
    {!done && <div className="row meta">
      {item.reviewed_at ? <span>Last reviewed <Time at={item.reviewed_at} /></span> : <span>Since creation</span>}
      <span>New requests: {item.requests}</span><span>Fact updates: {item.facts}</span><span>Local replies: {item.replies}</span>
    </div>}
    <div className="divided">
      {item.preview && <div className="review-line">
        <button className="small" onClick={() => jump(id, 'Inbox', item.preview_id!)}>Inbox ({inbox})<ArrowRight /></button>
        <span className="prose">{item.preview}</span>
      </div>}
      {item.latest_fact && <div className="review-line">
        <button className="small" onClick={open('Knowledge')}>Latest fact<ArrowRight /></button>
        <span className="prose">{item.latest_fact}</span>
      </div>}
      {item.next_request && <div className="review-line">
        <button className="small" onClick={() => jump(id, 'Messages', item.next_request_id!)}>Oldest open<ArrowRight /></button>
        <span className="prose">{item.next_request}</span>
      </div>}
    </div>
    <div className="row meta">
      <button className="small" onClick={open('Messages')}>Open thread<ArrowRight /></button>
      <span>{waiting} open</span><span>{claimed} claimed</span>
      {!!queued && <button className="small warning" onClick={open('Agents')}>{queued} queued locally<ArrowRight /></button>}
      {budget && <>
        <span>${dollars(budget.spent_micros)} spent</span><span>${dollars(budget.reserved_micros)} reserved</span>
        <span>{budget.actions}/{budget.max_actions} actions</span>
        <button className="small" onClick={open('Budget')}>{budget.paused ? 'Paused' : budget.expires_at <= Date.now() ? 'Expired' : budget.actions === budget.max_actions ? 'Action limit reached' : 'Budget'}<ArrowRight /></button>
      </>}
    </div>
    <div className="row between">
      <button className="small quiet" onClick={open('Journal')}>Full journal<ArrowRight /></button>
      {!done && <button disabled={busy || mark.isPending} onClick={() => mark.mutate()}><Check />Mark reviewed</button>}
    </div>
    <Failure error={mark.error} />
  </article>;
}

export function Review({ jump }: { jump: Jump }) {
  const { api, seq } = useSpace();
  const [all, setAll] = useState(false);
  const client = useQueryClient();
  const report = useQuery({
    queryKey: ['review'], staleTime: Infinity, refetchOnReconnect: false,
    queryFn: ({ signal }) => api.read('review', {}, signal),
  });
  const data = report.data;
  const items = data?.threads.filter(item => all || item.changes
    || item.uncertain || item.unsettled || item.inbox || item.waiting || item.claimed || item.budget?.reserved_micros);
  return <>
    <Header title="Catch up">
      <div className="row">
        <div className="segments" role="group" aria-label="Show threads">
          <button aria-pressed={!all} onClick={() => setAll(false)}>New or open</button>
          <button aria-pressed={all} onClick={() => setAll(true)}>All threads</button>
        </div>
        <button disabled={report.isFetching} onClick={() => report.refetch()}><RefreshCw />Refresh</button>
      </div>
    </Header>
    <p>Across all threads. Marking a summary reviewed keeps your inbox, claims and reservations intact. Costs cover only the Agora ledger.</p>
    {data && seq > data.seq && <div className="row between notice warning" role="status">
      New activity is not in this review. Refresh to include it.
    </div>}
    <Failure error={report.error} retry={() => report.refetch()} />
    {report.isPending && <p role="status">Loading review…</p>}
    {items?.map(item => <Card key={`${item.id}:${item.through}:${item.reviewed_at}`}
      item={item} jump={jump} busy={report.isFetching}
      reviewed={() => client.setQueryData<typeof data>(['review'], current => current && ({
        ...current, threads: current.threads.map(row => row.id === item.id && row.through === item.through
          ? { ...row, changes: 0, skipped: 0, latest_fact: null } : row),
      }))} />)}
    {items?.length === 0 && data && seq <= data.seq && <Empty icon={CheckCheck} title="All caught up">No new journal entries or outstanding work in any thread.</Empty>}
  </>;
}
