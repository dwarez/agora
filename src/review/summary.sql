WITH activity AS (
    SELECT t.id, t.title, r.reviewed_at,
           coalesce(max(e.seq),r.through,0) AS through,
           max(e.created_at) AS latest_at,
           count(e.seq) AS changes,
           count(*) FILTER (WHERE e.kind='fact.remembered') AS facts,
           count(*) FILTER (WHERE e.kind='message.request') AS requests,
           count(*) FILTER (WHERE e.kind='worker.completed') AS replies,
           count(*) FILTER (WHERE e.kind='rule.skipped') AS skipped
    FROM threads t
    LEFT JOIN reviews r ON r.thread=t.id
    LEFT JOIN events e ON e.thread=t.id AND e.seq>coalesce(r.through,0)
    WHERE ?1 IS NULL OR t.id=?1
    GROUP BY t.id
), workload AS (
    SELECT a.id,
           count(*) FILTER (WHERE m.status='open') AS waiting,
           count(*) FILTER (WHERE m.status='claimed') AS claimed,
           count(*) FILTER (WHERE m.status='uncertain') AS uncertain
    FROM activity a
    LEFT JOIN messages m ON m.thread=a.id AND m.kind='request' AND m.status!='acked'
    GROUP BY a.id
)
SELECT a.*, w.waiting, w.claimed, w.uncertain,
       (SELECT count(*) FROM messages WHERE thread=a.id AND recipient='owner' AND status='open') AS inbox,
       (SELECT count(*) FROM charges WHERE thread=a.id AND status='uncertain') AS unsettled,
       (SELECT count(*) FROM local_runs WHERE thread=a.id AND status='queued') AS queued,
       latest.id AS preview_id, substr(latest.body,1,240) AS preview,
       CASE WHEN a.facts>0 THEN
           (SELECT key||': '||substr(value,1,240) FROM facts WHERE thread=a.id AND searchable IS NOT NULL
            ORDER BY seq DESC LIMIT 1) END AS latest_fact,
       oldest.id AS next_request_id, oldest.topic||': '||substr(oldest.body,1,200) AS next_request,
       b.limit_micros, b.spent_micros, b.reserved_micros, b.actions, b.max_actions,
       b.active, b.max_parallel, b.expires_at, b.paused, b.revision
FROM activity a
JOIN workload w ON w.id=a.id
LEFT JOIN budgets b ON b.thread=a.id
LEFT JOIN messages latest ON latest.seq=(
    SELECT seq FROM messages WHERE thread=a.id AND recipient='owner' AND status='open' ORDER BY seq DESC LIMIT 1
)
LEFT JOIN messages oldest ON oldest.seq=(
    SELECT seq FROM messages WHERE thread=a.id AND kind='request' AND status='open' ORDER BY seq LIMIT 1
)
ORDER BY (w.uncertain + unsettled > 0) DESC, (inbox > 0) DESC,
         (queued > 0) DESC, (a.changes > 0) DESC, a.through DESC, a.id
