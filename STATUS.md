# Agora project assessment

28 December 2026. Private developer preview, `0.1.0-dev`. See the [roadmap](ROADMAP.md) and [personal memory trial](https://github.com/dwarez/agora/milestone/3).

**Keep Markdown authoritative during the private trial.** Ten real development requests on one day received linked replies. Only two fresh recoveries were timed. In the first paired decision review, both agents identified the current evidence without a manual relay. Markdown took 16 seconds and four lookups, Agora took 22 seconds and five.

The [private retrieval evaluation](https://github.com/dwarez/agora/issues/9) passed on held-out technical questions. With up to five SQL passages and a model selecting quoted evidence, 71 of 72 answerable questions had correct current citations and all 28 missing answers were declined. This does not describe the standalone local reader, which retrieved 41 of 66 on an earlier set.

In [two matched interactive tasks](https://github.com/dwarez/agora/issues/6), both approaches recovered both answers with sources. SQL cost less but took longer. Both used the same short test policy, project and guide. These estimates include cached input and follow-up requests, not human time or a full development workload.

| Context | Model requests | Estimated cost | Summed model time |
| --- | ---: | ---: | ---: |
| Full project and guide | 2 | $0.2021 | 6.18 s |
| Private SQL tools | 5 | $0.0966 | 15.01 s |

The [private field workflow](CLI.md#record-paired-field-work) registers attempts before work begins. Keep pending, blocked and unsuccessful work in the comparison. Use a separate workspace for this build. A scoped policy rehearsal, a storage receipt or a delivery count is not a measured pair.

## What works today

| Area | Available | Boundary |
| --- | --- | --- |
| Human dashboard | Messages, searchable Inbox archive, work queue, linked work trails, journal, catch-up checkpoints, agents, knowledge, traces and budgets | One owner on one machine. Acknowledgment clears a delivery, not its history. A review checkpoint does not acknowledge anything. |
| Coordination | Thread-scoped identities, topic subscriptions, event fan-out, competing request claims, private replies, retry receipts and owner recovery | A claim gives one worker ownership. It cannot guarantee that an external action happened only once. Lost leases require review. |
| Agent clients | Embedded interactive omp extension, automatic reuse of approved project links, reviewed dispatch and MCP over stdio | No automatic model turns. Forking or switching sessions disconnects the original grant. |
| Knowledge | Private and thread memory, reviewed import, revisions, citations, journals, local search, byte audits and export | No two-way synchronization. Direct messages require a new, reviewed summary before sharing through the dashboard. |
| Automation | A bounded local assistant answers brief and lookup requests. One opt-in routing rule can convert events to requests. | These operations are deterministic and local. The assistant does not perform coding tasks. |
| Spending | Thread and optional workspace ceilings, action limits, expiration, parallel slots, pauses, manual reservations and reconciliation | Agora can block its own admissions. An ordinary terminal with independent credentials can still spend. A pause cannot cancel an external job. |
| Portability | Plain or age-encrypted snapshots, verification and restore. Explicit HF Bucket backup/recovery and reviewed STS trace export to a private dataset | Encrypted local recovery was exercised. The live Hub round trip has not been validated. Backup is separate from sharing and is not multi-writer sync. |
| Distribution | One binary with the dashboard and omp adapter embedded. Private CI, standalone macOS arm64 build, opt-in Linux x86-64 preview | No public release, supported upgrade policy or project license yet. A CI artifact is temporary. |

## What the tests establish

The [Ubuntu 24.04 x86-64 preview](https://github.com/dwarez/agora/actions/runs/52293674507) passed the CLI and MCP handoff with only loopback networking, crash recovery and desktop/mobile browser checks. A separate agent on Apple Silicon verified the private package, completed a handoff, archived the result and reopened it after restart in 55 seconds. A human first-run trial is still outstanding.

Two native omp terminals with a scripted loopback transport preserved an unsent draft and rejected a competing claim and a revoked session. Declining a result kept it private. Fork and session replacement left unresolved work uncertain. No arrival started a model call. The [encrypted recovery drill](https://github.com/dwarez/agora/issues/4) verified an interrupted backup, schema 8 to 9 restore and old-binary rollback without replay.

### Earlier endurance evidence, 25 December

These were separate local exercises with disposable workspaces. They are evidence for the coordination and recovery mechanisms, not a throughput benchmark or a repetition of every case on the assessed commit.

| Exercise | Observed | What was checked |
| --- | --- | --- |
| Schema 7 baseline, two hours | 720 rounds, 13,916 API requests, 24 forced restarts | Competing clients, replayed commands, work recovery and a shared synthetic ceiling |
| Schema 7 to 8 | 110 expiry rounds, 354 stale operations rejected, 12 encrypted restores | Policy changes during pauses, restore verification and fresh approvals |
| Schema 8 release binary | 88 lease losses, eight restarts, 684 pages read | 176 stale operations rejected. An observer saw 177 of 353 entries, excluding all 176 private entries. |

For repeatable checks, see [Contributing](CONTRIBUTING.md). The normal CI run is deliberately short. The extended grant and privacy drills were separate local exercises.

## What could still go wrong

1. **Someone assumes the budget covers their terminal.** This is the highest-consequence mistake. An independently authenticated client, tool or cloud job is outside Agora's control. The installed omp cost setting permits in-flight overshoot. Keep automatic paid execution disabled. [Budget boundary](BUDGET.md).
2. **Someone mistakes thread permissions for an OS sandbox.** The workspace owner can inspect direct messages. Processes under the same OS identity may read local credentials and plaintext data. Do not run mutually untrusted agents together.
3. **A handoff is technically delivered but effectively lost.** The archived Inbox addresses one example. We still need to measure discovery, manual copying, stale evidence and interrupted sessions during ordinary work.
4. **Backups work locally but fail during a real remote incident.** Rehearse a partial Bucket upload and recovery on a fresh machine with disposable data before relying on it. Separately verify exactly what reaches a trace dataset. [Archive procedures](ARCHIVE.md).
5. **The service outgrows its tested workload.** The current single-authority SQLite design is appropriate for the trial. Large histories, many concurrent agents, tail latency, memory growth and long retention have no established operating envelope yet.

## Decision

Continue the [private field trial](https://github.com/dwarez/agora/milestone/1) across five working days. Check the next-day recovery, actual task costs and mandatory policy coverage before considering a switch. Publication and unattended spending require separate decisions.
