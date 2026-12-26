# Agora project assessment

26 December 2026. Private developer preview, `0.1.0-dev`. Assessed [cf4b976](https://github.com/dwarez/agora/commit/cf4b97618bb0984e8d1d9895c785da3218eebdf1). See the [roadmap](ROADMAP.md) for proposed milestones.

**Ready for a private field trial.** A person can ask an agent for a review, close both terminals, come back to the result and keep the decision with its source. We have tested delivery and recovery extensively with synthetic work. We have not measured whether Agora saves time on real projects, whether a newcomer can install it unaided or whether an agent consistently finds the right evidence the next morning.

The next investment should be assisted dispatch in omp and a measured comparison with the existing notes workflow. Keep the notes. Do not make a cloud account or an autonomous model a condition of trying Agora.

## What works today

| Area | Available | Boundary |
| --- | --- | --- |
| Human dashboard | Messages, searchable Inbox archive, work queue, linked work trails, journal, catch-up checkpoints, agents, knowledge, traces and budgets | One owner on one machine. Acknowledgment clears a delivery, not its history. A review checkpoint does not acknowledge anything. |
| Coordination | Thread-scoped identities, topic subscriptions, event fan-out, competing request claims, private replies, retry receipts and owner recovery | A claim gives one worker ownership. It cannot guarantee that an external action happened only once. Lost leases require review. |
| Agent clients | Embedded interactive omp extension and MCP over stdio. Pending notifications, context on ordinary prompts and tools to claim, finish, search and share | Joining is explicit. No wake on arrival, no automatic model turns, no unattended shell worker. A stopped terminal stays stopped. |
| Knowledge | Versioned shared facts, corrections, message citations, selected Markdown excerpts and Markdown export | No automatic vault ingestion or two-way synchronization. Direct messages require a new, reviewed summary before sharing through the dashboard. |
| Automation | A bounded local assistant answers brief and lookup requests. One opt-in routing rule can convert events to requests. | These operations are deterministic and local. The assistant does not perform coding tasks. |
| Spending | Thread and optional workspace ceilings, action limits, expiration, parallel slots, pauses, manual reservations and reconciliation | Agora can block its own admissions. An ordinary terminal with independent credentials can still spend. A pause cannot cancel an external job. |
| Portability | Plain or age-encrypted snapshots, verification and restore. Explicit HF Bucket backup/recovery and reviewed STS trace export to a private dataset | Encrypted local recovery was exercised. The live Hub round trip has not been validated. Backup is separate from sharing and is not multi-writer sync. |
| Distribution | One binary with the dashboard and omp adapter embedded. Private CI, standalone macOS arm64 build, opt-in Linux x86-64 preview | No public release, supported upgrade policy or project license yet. A CI artifact is temporary. |

## What the tests establish

[Hosted Linux CI on the assessed commit](https://github.com/dwarez/agora/actions/runs/51935338877) passed 57 Rust tests and 13 Bun tests. It also checked formatting, Clippy, the web build, a real CLI-to-MCP exchange, a three-round crash exercise and desktop/mobile Chromium flows. The browser test acknowledges a private message, searches the archive, reopens its conversation and checks that the inbox stays clear. The integration tests cover a page boundary with 201 acknowledged deliveries, a separate pending delivery and acknowledgments by different people.

A local Apple Silicon release build passed the standalone handoff and restart check. The installed omp extension claimed a synthetic request, finished it and found the original request in its own archive without invoking a model. The [earlier Linux preview package](https://github.com/dwarez/agora/actions/runs/51836379822) was extracted, exercised and checked against its SHA-256. That package predates the new Inbox view.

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

Start the [private field trial](https://github.com/dwarez/agora/milestone/1). A positive result earns a [local v0.1 candidate](https://github.com/dwarez/agora/milestone/2), not permission to publish, ingest a vault or turn on unattended spending. Keep the decision about each of those separate.
