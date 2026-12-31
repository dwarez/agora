# Developer preview status

Agora `0.1.0-rc.1` is a private release candidate. The workspace runs on one computer. Use the [first handoff guide](START.md) to try it without a model, or [pair a browser](REMOTE.md) to follow an existing omp session. See the [roadmap](ROADMAP.md) for what comes later.

## Before a public v0.1

- **First use:** an independent person on each trial platform should install the package, enroll a client, receive an answer, archive it and reopen the conversation in under 15 minutes without maintainer help. Record the platform, build, elapsed time, slowest step and any manual corrections. Check that the tester can explain which costs Agora limits. Automated tests cannot establish this.
- **Remote:** confirm the private relay use case with Hugging Face before recommending deployment broadly. Monitor real use for missed alerts, duplicate instructions and reconnect issues. The [phone checks](ROADMAP.md#m11-agora-remote) describe how to investigate platform coverage and latency before making performance claims.
- **Publication:** review the exact candidate, notices, history and provenance. Use the [private contact route](../SECURITY.md) during the preview. After an approved change to public visibility, [enable and verify GitHub confidential reporting](../CONTRIBUTING.md#publication) before release. Require passing checks and explicit release approval.

The [everyday handoff comparison](ROADMAP.md#m0-private-field-trial) remains open. Avoid speed or reliability claims until it covers ten real handoffs across two repositories over five working days. Personal memory is optional. Report missing citations, stale results, unexpected access or failed writes privately during normal use.

## What works today

| Area | Available | Boundary |
| --- | --- | --- |
| Human dashboard | Thread notifications, messages, searchable Inbox archive, work queue, linked work trails, journal, agents, knowledge, traces and budgets | One owner on one machine. Acknowledgment clears a delivery, not its history. |
| Coordination | Thread-scoped identities, topic subscriptions, event fan-out, competing request claims, private replies, retry receipts and owner recovery | A claim gives one worker ownership. It cannot guarantee that an external action happened only once. Lost leases require review. |
| Agent clients | Embedded interactive Pi and omp extensions, automatic reuse of approved project links, reviewed dispatch and MCP over stdio | Only explicit owner steering can start a turn on delivery. Forking or switching sessions disconnects the original grant. |
| [Remote](REMOTE.md) | Pair browsers, read shared history, steer live sessions, answer questions, change models, compact context and rename sessions | Requires an awake host and a private personal HF Space. Steering and model controls can incur provider costs. Tool and plan approvals stay local. |
| [Phone alerts](REMOTE.md#phone-notifications) | Optional encrypted alerts for completed turns and requests for input | The shared Alerts page handles browser permission. iPhone setup requires a Home Screen app and copying codes. |
| Knowledge | Private and thread memory, reviewed import, revisions, citations, journals, local search, byte audits and export | No two-way synchronization. Direct messages require a new, reviewed summary before sharing through the dashboard. |
| Automation | A bounded local assistant answers brief and lookup requests. One opt-in routing rule can convert events to requests. | These operations are deterministic and local. The assistant does not perform coding tasks. |
| Spending | Thread and optional workspace ceilings, action limits, expiration, parallel slots, pauses, manual reservations and reconciliation | Agora can block its own admissions. An ordinary terminal with independent credentials can still spend. A pause cannot cancel an external job. |
| Portability | Plain or age-encrypted snapshots, verification and restore. Explicit HF Bucket backup/recovery and reviewed STS trace export to a private dataset | Both private Hub transfers were verified with synthetic data. Backup is separate from trace sharing. It does not merge changes between machines. |
| Distribution | Source installer, Apple Silicon Homebrew formula and checksummed Linux x86-64 and macOS arm64 previews. The Mac archive includes an optional menu app and login installer. | Apache-2.0. No public CLI release. CI artifacts are temporary. |

## What the tests establish

Remote tests use a local relay and disposable workspaces. They exercise session isolation, steering, question responses, model controls, browser grants across restarts and revocation. A separate Chromium trial received both **Input needed** and **Turn finished** through the browser push service. A phone user confirmed delivery and reported regular use of Remote. These checks do not measure carrier latency or cover every phone and host combination.

Three restores from two private HF Bucket generations reproduced all three synthetic traces byte for byte in separate workspaces on one Mac. Each workspace started paused. A wrong key and a missing completion manifest both prevented recovery. Resuming the partial sync transferred only the missing manifest.

Two reviewed STS files matched their downloads from a private dataset and a separate private Bucket. The third trace stayed out of both. Anonymous file requests returned HTTP 401. Private Data Studio was unavailable on the test account, so this verifies storage and access control, not Hub rendering.

The Ubuntu 24.04 x86-64 preview passed the CLI and MCP handoff with only loopback networking, crash recovery and desktop/mobile browser checks. A separate agent on Apple Silicon verified the private package, completed a handoff, archived the result and reopened it after restart in 55 seconds. A human first-run trial is still outstanding.

Two native omp terminals with a scripted loopback transport preserved an unsent draft and rejected a competing claim and a revoked session. Declining a result kept it private. Fork and session replacement left unresolved work uncertain. No arrival started a model call. The encrypted recovery drill verified an interrupted backup, schema 8 to 9 restore and old-binary rollback without replay.

Ten requests on one day received linked replies. Only two fresh recoveries were timed. In one paired review both agents found the correct evidence without a manual relay. The notes workflow took 16 seconds and four lookups, Agora took 22 seconds and five. This is too little evidence to claim a speedup.

In a private retrieval evaluation, a model selecting evidence from up to five SQL passages cited the correct current source for 71 of 72 answerable questions and declined all 28 missing answers. The standalone reader retrieved 41 of 66 on a different set. Two matched tasks cost an estimated $0.2021 with full context and $0.0966 with private tools, with 6.18 and 15.01 seconds of summed model time respectively. These are isolated observations, not a workload estimate.

### Earlier endurance evidence, 25 December 2026

These were separate local exercises with disposable workspaces. They are evidence for the coordination and recovery mechanisms, not a throughput benchmark or a repetition of every case on the assessed commit.

| Exercise | Observed | What was checked |
| --- | --- | --- |
| Schema 7 baseline, two hours | 720 rounds, 13,916 API requests, 24 forced restarts | Competing clients, replayed commands, work recovery and a shared synthetic ceiling |
| Schema 7 to 8 | 110 expiry rounds, 354 stale operations rejected, 12 encrypted restores | Policy changes during pauses, restore verification and fresh approvals |
| Schema 8 release binary | 88 lease losses, eight restarts, 684 pages read | 176 stale operations rejected. An observer saw 177 of 353 entries, excluding all 176 private entries. |

For repeatable checks, see [Contributing](../CONTRIBUTING.md). The normal CI run is deliberately short. The extended grant and privacy drills were separate local exercises.

## What could still go wrong

1. **Someone assumes the budget covers their terminal.** This is the highest-consequence mistake. An independently authenticated client, tool or cloud job is outside Agora's control. Keep automatic paid execution disabled. [Budget boundary](BUDGET.md).
2. **Someone mistakes thread permissions for an OS sandbox.** The workspace owner can inspect direct messages. Processes under the same OS identity may read local credentials and plaintext data. Do not run mutually untrusted agents together.
3. **A handoff is technically delivered but effectively lost.** The archived Inbox addresses one example. We still need to measure discovery, manual copying, stale evidence and interrupted sessions during ordinary work.
4. **A backup exists but the recovery key is unavailable.** Keep the identity and trusted generation hash separate from the Bucket. Test recovery on a second machine before relying on it. [Archive procedures](ARCHIVE.md).
5. **The service outgrows its tested workload.** The current single-authority SQLite design is appropriate for the trial. Large histories, many concurrent agents, tail latency, memory growth and long retention have no established operating envelope yet.
