import { useInfiniteQuery } from '@tanstack/react-query';
import { Reply } from 'lucide-react';
import { Failure, More, Time } from './ui';
import { useSpace } from './workspace';

export function WorkTrail({ id, back }: { id: string; back: () => void }) {
  const { thread, api, showMessage, name } = useSpace();
  const trail = useInfiniteQuery({
    queryKey: ['thread', thread, 'trail', id],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam, signal }) => api.read('trail', { thread, id, after: pageParam }, signal),
    getNextPageParam: page => page.more ? page.messages.at(-1)?.id : undefined,
  });
  const topics = new Map<string, string>();
  function open(target: string) {
    if (target === id) back();
    else showMessage(target);
  }
  return <>
    <p className="hint">From the original message, oldest first. Only visible branches are shown. Linked requests close independently.</p>
    <Failure error={trail.error} retry={() => trail.refetch()} />
    {trail.isPending && <p role="status">Loading linked work…</p>}
    <section className="panel divided" aria-label="Work trail">
      {trail.data?.pages.map(page => page.messages.map(item => {
        topics.set(item.id, item.topic);
        return <article className="pad stack" key={item.id}>
          <div className="row">
            <span className={`tag ${item.kind}`}>{item.kind}</span>
            <strong className="grow">{item.kind === 'steer' ? 'Private instruction' : item.topic}</strong>
            <Time at={item.created_at} />
          </div>
          <div className="row meta">
            <strong>{name(item.actor)}</strong>
            {item.reply_to ? <button className="small quiet" onClick={() => open(item.reply_to!)}>
              <Reply />{topics.get(item.reply_to)}
            </button> : <span>Origin</span>}
            {item.id === id && <span className="tag">Selected</span>}
          </div>
          <div className="prose">{item.preview}</div>
          <div className="row meta">
            <span className={item.status === 'uncertain' ? 'warning' : ''}>
              {item.status !== 'acked' ? item.status : item.kind === 'steer' ? 'Picked up by agent' : 'Closed'}
            </span>
            {item.claimed_by && <span>{name(item.claimed_by)}, attempt {item.attempt}</span>}
            <span className="grow" />
            <button className="small" onClick={() => open(item.id)}>Open message</button>
          </div>
        </article>;
      }))}
    </section>
    <More result={trail} />
  </>;
}
