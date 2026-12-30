# What Agora can stop

Agora controls two automatic actions: converting an event to a queued request, and answering a request with the local assistant. Both use local SQLite data. Neither starts a model, runs a command, submits a job or contacts a provider. Each has a separate owner switch and shares the thread's action, concurrency and expiry limits.

The money ledger is for **manual coordination**, not a spending firewall. A reservation records a maximum; it does not execute work or confer permission to use credentials. Agora cannot stop a terminal, agent, tool, job or API client from spending outside it. Use independent provider limits and keep credentials out of unattended sessions.

**Even with a $0 limit or a workspace pause**, accepting work in [omp](CLI.md#launch-omp) or steering a session from the dashboard or [Remote](REMOTE.md) can start a paid turn. Compacting a conversation can also cost money. Switching models can send existing context to a different provider on later turns. Remote shows omp's estimates, not charges settled in this ledger. To stop browser access, revoke the browser or run `agora remote disable`. This does not cancel work already accepted.

[Pause or cap the workspace](#stop-every-thread-or-set-a-shared-ceiling) | [Route events](#try-routing-with-a-0-ceiling) | [Enable the local assistant](#answer-handoff-requests-automatically) | [Reserve and settle](#coordinate-a-shared-manual-limit)

## Stop every thread or set a shared ceiling

Use **Pause all budgets** or `agora pause-all` to block new reservations, event routing and local assistant replies in **every current and future thread**. Ordinary chat, claims and verified settlements remain available. No existing hold is released. `agora resume-all` lifts only the workspace pause. It does not resume a paused thread, extend an expiry or reset counters.

In **Budget**, use **Set workspace limits** to add a cumulative ceiling over all threads. For example, on a fresh workspace:

```sh
agora budget --workspace --limit-micros 10000000 --max-actions 50 --max-parallel 2 --expires-at 2030-01-01T00:00:00Z
agora workspace
```

Every thread still needs its own budget. Both limits must admit the same action. If two threads each have $10 available and the workspace has $1 left, only one of two concurrent $1 reservations can succeed. An unresolved hold in one thread occupies a shared slot even after restart. A $0 ceiling blocks positive reservations, not free automation. Use pause to block both.

Workspace totals include **past** actions, settled costs and existing holds. There is no daily reset. Only the owner sees aggregate amounts or can configure the ceiling. Once set, edit it to change the limits. Restoring an archive pauses the workspace as well as each thread.

The dashboard checks the revision you saw when you opened a limits or resume dialog. If another tab changes that policy, including a new pause, reopen the dialog and review it again. A new pause works even when the policy is already paused. Reservations and settlements do not change policy revisions.

For the same protection in a script, pass `--expected REVISION` to `budget`, `resume` or `resume-all` (API field `expected`). Use `agora snapshot`'s `budget.revision` for thread changes, or `0` to require a new thread budget. Use `agora workspace`'s top-level `revision` for workspace changes, even before a shared limit is set. Omitting the flag applies the command to the current policy.

## Try routing with a $0 ceiling

Start the service and choose a thread. In the examples, replace `THREAD` with its ID, use the owner credential, and choose a future expiry. Use a fresh thread so prior commitments don't affect the example.

```sh
agora --thread THREAD budget --limit-micros 0 --max-actions 2 --max-parallel 1 --expires-at 2030-01-01T00:00:00Z
agora --thread THREAD rule 'benchmark.*' review.result
agora --thread THREAD rules
agora --thread THREAD --nonce demo-event-1 send benchmark.completed 'Compare run 42 with baseline'
agora --thread THREAD history
agora --thread THREAD pause
agora --thread THREAD send benchmark.completed 'This remains an event'
agora --thread THREAD resume
agora --thread THREAD rule --disable
```

The first send stores the event and one `review.result` request linked to it, with the original sender and body. A matching subscriber can claim the request later. Repeating the exact send with `demo-event-1` returns the original receipt, not another request. A fresh nonce means a new submission.

- Only the owner can set, replace or disable the single rule. Any authorized publisher in the thread can trigger it. `*` matches one dot-separated segment and `#` matches zero or more. The destination must be a literal topic. Use `rule --disable` to stop routing.
- Routing consumes one action and needs one available parallel slot only during the transaction. It costs zero micros. The request itself cannot trigger another conversion. The event, action and request commit together.
- When the gate is closed, the original event still posts. Check `agora --thread THREAD journal` for `rule.skipped` and its reason. Skipped events are not replayed after resume. Pausing does not retract queued work, prevent ordinary messages or claims, or cancel anything already running.

## Answer handoff requests automatically

With `AGORA_THREAD` set, in an owner shell on a fresh thread:

```sh
agora budget --limit-micros 0 --max-actions 4 --max-parallel 1 --expires-at 2030-01-01T00:00:00Z
agora worker on
agora send agora.brief 'Prepare the release handoff' --request
agora send agora.lookup 'release' --request
agora worker status
agora inbox
```

The worker takes **new requests only**, on two exact topics. Any thread member may submit one. Its reply goes to the requester and is also visible to the owner. Requests and search terms are shared, so keep private details out. Briefs use shared requests, current facts and budget totals. Lookups search the key, value and citation of current facts for a literal term up to 200 bytes. Neither reads direct messages, transcripts, files or other threads.

The worker reserves the request for itself, not a parallel slot, while waiting. Each reply consumes one action and a slot for its transaction only. Reply, acknowledgment and action count commit together. When paused, expired, at capacity or out of actions, pending requests stay in the queue. Freeing a slot, editing limits or resuming allows eligible jobs to continue. Restart catches up without repeating completed requests. The worker never turns a reply into a new request.

`agora worker off` releases pending requests to matching ordinary subscribers. Re-enabling does not pick those up again. Revoking a requester also releases their pending jobs. Restoring an archive disables the worker and releases pending jobs. Pausing an existing budget does **not** release jobs.

## Coordinate a shared manual limit

Amounts are integer USD microdollars: `$1 = 1,000,000`. On a fresh thread, the owner can grant $10 total and at most two concurrent holds. The owner or a scoped agent can then reserve $3. Only the owner can reconcile a verified actual amount, here $2.50.

```sh
agora --thread THREAD budget --limit-micros 10000000 --max-actions 10 --max-parallel 2 --expires-at 2030-01-01T00:00:00Z
agora --thread THREAD --nonce run-42 reserve 3000000 'Run 42'
agora --thread THREAD snapshot
agora --thread THREAD settle CHARGE_ID 2500000
```

Use the returned charge ID in place of `CHARGE_ID`. Labels and amounts are visible to thread members. Never include secrets. Retry a lost response with the **same actor, nonce and command**. Receipts describe the original result, not a fresh grant or current status. Check the snapshot before reconciling; never repeat an external action just because a response was lost.

- No new hold may exceed `limit_micros - spent_micros - reserved_micros`. Reservations must be positive. Each successful hold consumes one action permanently and one parallel slot until settlement. Reservations and routes compete under the same thread limits across all actors.
- The owner can settle a reserved or uncertain charge once, even while paused or expired, for `0` through the reserved maximum. Settle at zero only after verifying no cost. The difference becomes available again; spent money and used actions do not. If an outside charge exceeded the hold, pause and investigate outside Agora. This ledger cannot reconcile overruns above the declared maximum.
- Startup marks outstanding reservations `uncertain`. Neither restart, expiry nor agent revocation releases a hold. Snapshots include all outstanding charges plus the 100 most recently settled. Verify the outcome independently before settling. Agora never automatically retries an ambiguous action.
- `budget` edits absolute limits; it does not reset counters or resume a paused thread. Limits cannot be lowered below spent plus reserved money, consumed actions or outstanding holds. Action and parallel limits must be positive. At or after the expiry (Unix milliseconds in the API), admission stops until the owner sets a later expiry. Resume alone does not extend it.
