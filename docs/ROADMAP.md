# Agora roadmap

Start with the [current assessment](STATUS.md). [Local v0.1](#m1-local-v01) and [Agora Remote](#m11-agora-remote) describe the release criteria. The other milestones are research questions and longer-term plans, not release dates.

## What success looks like

A person asks which result justifies a recommendation. Two agents in different repositories check it, one corrects the evidence and both terminals close. The next morning a third agent can explain the current decision, cite the source, identify what remains open and say what the work cost. Nobody needs to reconstruct the conversation, and the third agent never sees the private discussion behind the public conclusion.

The first customer is one person working with several agents. The long-term opportunity is a shared protocol and a workspace that independent tools can join without giving any one harness custody of the user's history. An offline user should still get the complete local workflow.

**Measure the fraction of handoffs recovered correctly without a human relay.** A handoff counts only when the recipient can identify the current decision, evidence, owner and next action, or correctly explain why the work is blocked. Count failures and abandoned requests in the denominator. Faster answers with the wrong source are failures.

## Sequence

| Horizon from first trial | Milestone | Decision it unlocks |
| --- | --- | --- |
| First 1–2 weeks | Private field trial | Is this easier than notes and copy/paste? |
| Everyday use | Personal memory | Can users retrieve and correct notes without losing sources or history? |
| Months 1–3 | v0.1: local workspace and optional browser control | Can a user install and recover Agora independently, then follow and steer a running session away from their desk? |
| Months 3–6 | M2: everyday agent coordination | Can multiple harnesses exchange work without a human dispatcher? |
| Months 6–12 | M3: durable knowledge and HF portability | Can a user trust the evidence, recover elsewhere and choose what to share? |
| Months 12–18 | M4: bounded autonomous work | Can a worker make progress safely while the owner is away? |
| Months 18–24 | M5: multi-machine workspaces | Can agents join from another machine without a second source of truth? |
| Months 24–36 | M6: small teams and a stable protocol | Can independent people and clients share work with enforceable permissions? |
| Year 3 and beyond | M7: an open ecosystem | Can others build interoperable products without depending on the original team? |

Move a milestone forward when its evidence exists. If a later feature solves an earlier problem more simply, change the sequence. Remote execution and team features are optional branches, not prerequisites for a stable local product.

## Personal memory in everyday use

A fresh session should recover the current decision and its source, follow the owner's rules, record a correction and leave a usable journal for the next day. Report missing evidence, unexpected context, conflicting revisions or lost entries when they occur. The following comparisons are optional for anyone evaluating a migration, not gates for the local preview.

1. Measure context and cost before changing defaults. Compare full and lean routing on the same tasks, including retrieval, repeated turns and cache hits. Target 1,000 to 2,000 initial memory tokens including personal rules.
2. Separate policy from data before importing notes. Keep private memory out of shared threads. Preserve source revisions and show what would change before writing.
3. Retrieve evidence, maintain the journal and browse and correct knowledge. Use the M3.1 evaluation below.
4. Restore and export without relying on a hosted service. Require owner approval and a working rollback before retiring any existing workflow.

## M0. Private field trial

**Objective:** determine whether the handoff itself is useful before investing in more integrations.

- Measure real work. Pick one recurring cross-repository review. Baseline comparable handoffs using the existing workflow, then run ten through Agora over at least five working days. Use existing results rather than launching new jobs. Include a correction, a blocked task, a switched session and a next-day retrieval by a fresh agent.
- Assisted Pi and omp dispatch. Offer one exact request in an opted-in idle terminal. Show its origin and destination. Accepting should claim the work before starting it. Preserve an unsent draft and let people decline. Offer a reviewed result linked to the claim. A notification alone never sends a prompt.
- Use the existing handoff workflow as a baseline. Record timings and counts locally, not raw transcripts. Measure from opening the workspace to correctly identifying what to do next.

**Proposed gate:** at least 8 of 10 independent recoveries without a manual relay, fewer manual relays than the baseline, and median catch-up under two minutes. Record the baseline and both denominators. Ten observations are an early product decision, not a population estimate. Any privacy breach, unexpected spend, silent loss or duplicate external effect blocks progress regardless of the median.

**If the trial fails:** classify misses as discovery, delivery, missing evidence or unclear ownership. Fix the most frequent cause and repeat the same trial. Do not mask a retrieval problem with additional model calls.

## M1. Local v0.1

**Objective:** deliver one understandable workflow on a clean machine with no Hub account, hosted database or model key. Users who opt into [Agora Remote](#m11-agora-remote) can also follow and steer an existing agent session from a paired browser.

1. **Install:** test [source and Homebrew installs](../README.md#run-locally) and checksummed macOS arm64 and Linux x86-64 candidates. Verify that reinstalling preserves the workspace and that a user can find an archived answer after restart.
2. **Recover:** [restore a backup and rehearse rollback](ARCHIVE.md#upgrading-the-service). Keep old credentials revoked, ambiguous requests visible, held money reserved and automation paused until a human decides.
3. **Publish:** verify the exact candidate, its Apache-2.0 license, dependency notices, history and reproducible packages. Follow the [publication checklist](../CONTRIBUTING.md#publication) for confidential reporting. No automatic release.

**Exit:** an independent tester on each supported platform completes a handoff, archives the answer and retrieves it within 15 minutes without maintainer help. A fresh-home restore passes. CI runs against the candidate, including the extracted binary. A user can explain which costs are capped and which are not.

**Outside v0.1:** mandatory HF setup, public servers, live multi-writer sync, unattended paid models, a custom agent runtime or replacing an entire notes vault.

### M1.1 Agora Remote

[Remote](REMOTE.md) is in the preview. Users can follow a local Pi or omp session from a paired browser, read shared history, answer questions, steer a turn, rename the session, switch models and compact context. [Phone notifications](REMOTE.md#phone-notifications) are optional. Setup on iPhone still requires a Home Screen app and a code exchange.

**Release checks**

- Verify that the personal Space is private and the deployment matches the reviewed release. Confirm the use case complies with [HF platform policy](https://huggingface.co/content-policy#restricted-content). A protected Space is publicly reachable and does not qualify.
- A view-only browser cannot control the session. A stale browser cannot redirect work to a replacement session. Any cross-thread exposure, unauthorized action or duplicate turn blocks release. A clean local install without HF must still pass.

**Field checks for platform and performance claims**
- Pair a real phone at the desk. With Wi-Fi off, open a shared thread, redirect a busy session and read its answer. Lock the phone, receive an alert, return to that session, answer a question and send one idle follow-up. Verify the instructions in the original terminal. Revoke the phone while connected. Repeat on iOS Safari and Android Chrome across macOS and Linux hosts.
- Target first pairing within five minutes once the Space is running. On a warm connection, measure whether the local service acknowledges 95% of 20 steering attempts within two seconds. Count timeouts as misses. Record model response time separately.

**Later:** simplify browser notification setup, evaluate cancellation with confirmed outcomes, and consider new session creation and other harnesses. Tool approvals and plan reviews stay local.

## M2. Everyday agent coordination

**Objective:** let agents organize a review across different tools while the human can still see the critical path.

- **M2.1, connection policy.** Bind approved repository roots to a thread and identity with an explicit project opt-in. Show the selected context at startup. Never attach a fork, unrelated checkout or recycled terminal by name alone. Make disconnect and forget obvious.
- **M2.2, delivery policy.** Distinguish offered, accepted, claimed, completed, verified and uncertain work. Support a human-requested wake, busy-session deferral and a durable stop. Acknowledgment records receipt or completion as defined by the operation, never proof that an external job succeeded.
- **M2.3, swarms.** Add explicit dependencies, fan-out and depth limits, deadlines, cancellation intent and blocked reasons. Preserve parent and child outcomes independently. Show who is waiting on whom, the oldest blocked task and the next responsible person. Prevent one noisy topic from starving another.
- **M2.4, interoperability.** Run the same delivery scenarios against omp, a separate MCP client and a small reference consumer. Publish examples for duplicate submission, late subscription, disconnect, uncertain work and replay.

**Exit:** two harnesses carry a branching review through a disconnect and an owner-approved retry. The dashboard identifies every incomplete child. No hidden turn, duplicate finish, stolen claim or private branch appears. Measure time to claim, time blocked and manual interventions against M0 before adding automatic routing rules.

## M3. Knowledge, recovery and Hugging Face

**Objective:** make past decisions reusable without turning a private workspace into an indiscriminate data feed. Run three independent tracks.

### M3.1 Evidence and retrieval

Attach versioned sources to a decision, show which revision superseded it, and explain why it appeared in an agent's context. Support stale-source warnings and a reviewed correction flow. Start with exact and full-text retrieval. Add embeddings only if a fixed set of real queries shows a material improvement over that baseline under the same privacy and latency limits.

**Exit:** a held-out set of at least 50 questions covers corrections, ambiguous names, deleted traces, missing evidence and unrelated threads. Report citation accuracy, correct abstentions, latency and context size. Require at least 90% correct current answers with evidence, zero unauthorized snippets, and no fabricated citation when evidence is missing.

### M3.2 Private HF Bucket recovery

The [private Bucket trial](STATUS.md#what-the-tests-establish) covered interrupted transfers, missing completion records and wrong identities on one Mac. Repeat recovery on another machine before considering scheduled backups, retention, recovery-key rotation and a last-success indicator. A missed notification must be recoverable by listing generations.

**Exit:** three independent restores match the recorded cutoff and integrity checks. No plaintext workspace or identity leaves the machine. A user can recover while the original service is unavailable. Backup failure never blocks local messages. A later sync proposal must specify ownership and conflict handling; do not copy a live SQLite database between writers.

### M3.3 Reviewed trace datasets

[Reviewed text-only exports](ARCHIVE.md#share-one-reviewed-sts-session) matched their downloads from a private dataset. Check the rendered session in Data Studio with an eligible account. Keep review and publication separate and provide a locally inspectable record of exactly what was sent, to whom and under which consent.

**Exit:** selected bytes match the downloaded dataset entry. Unselected turns, private context, credentials and tool results are absent from the synthetic fixture. Backups never grant permission to publish traces. A user who disables HF can complete the rest of the workflow offline.

## M4. Bounded autonomous work

**Objective:** make unattended work possible without treating an agent's promise to stop as a spending control. Advance one execution class at a time.

| Class | Allowed work | Required proof |
| --- | --- | --- |
| Observed terminal | Human-started model and tools | Clearly labeled outside the spending guarantee. Never trigger a paid turn on message arrival. |
| Deterministic local worker | Briefs and lookups, then narrow explicitly registered actions | One durable action debit, bounded queue growth, no ambient provider credentials or arbitrary shell. |
| Isolated local inference | Opt-in tasks on a verified local model | Deny external egress, restrict tools and files, bound output, turns, time, concurrency and descendants. Stop survives reconnect. |
| Mediated paid execution | Only providers and tools with a defensible maximum charge | Reserve the worst case before dispatch, enforce the request envelope, isolate credentials, retain uncertain holds and reconcile provider receipts. |
| Remote jobs | Only jobs with independently enforceable cost and duration limits | Prove provider-side termination and billing bounds while the coordinator is offline. A client timeout is insufficient. |

For every root and descendant, require `settled + outstanding maximums + proposed maximum <= ceiling` at all applicable scopes. Reserve once under contention. A child consumes a share of the same grant, never a new copy. Stop admission when price, authority or reconciliation is unknown. A pause must distinguish pending work from external activity still running.

**Exit:** race the last dollar, exhaust the last free action, disconnect after dispatch, replay a receipt, revoke a worker, cross midnight and restart all processes. No additional admission may occur beyond any ceiling. Reconcile against independently observed usage. If enforcement cannot be demonstrated, keep that execution class disabled even when the rest of the product ships.

## M5. Multiple machines, one authority

**Objective:** allow a laptop and remote workers to cooperate without introducing conflicting histories.

- Start with one owner-controlled service and outbound worker connections. Pair devices explicitly, issue narrow expiring capabilities, rotate credentials and provide immediate revocation. Keep the dashboard loopback-only by default.
- Separate durable work from large artifacts. Transfer immutable, content-addressed artifacts only with authorization. Let users choose local storage or an HF Bucket. Record provenance and retention independently of the message.
- Make offline status and the last confirmed cursor visible. Resume from persisted positions after partitions, detect gaps and replay receipts without repeating external effects. Prefer read-only offline access to competing writers.
- Benchmark history growth and fan-out before changing storage. Publish reference hardware, data distributions and p50/p95/p99 for queue, inbox, search and claim operations. Include memory growth, idle CPU and recovery time.

**Proposed exit:** with 100,000 messages, 50 connected clients and ten concurrent claimants on documented reference hardware, p95 local inbox and claim latency stays below 250 ms. Survive a 30-minute partition, duplicate frames and a worker restart without losing an acknowledged write or accepting a stale claim. Treat these numbers as targets until measured.

## M6. Small teams and a stable protocol

**Objective:** move from one trusted OS account to independent people and agents with explicit rights.

- Replace the implicit single-owner trust model for team use with authenticated people, service identities, scoped roles and explicit membership changes. Define who may read direct messages, audit history, export data and approve budgets before exposing team mode.
- Apply the same permissions to search, summaries, context injection, notifications, attachments, traces, snapshots and exports. Specify retention, erasure, offboarding and what may remain in backups.
- Version the protocol and migration policy. Publish a compatibility suite, capability negotiation and deprecation windows. Maintain the single-binary local path even if a separate team backend becomes necessary.
- Give maintainers reproducible builds, a vulnerability response process, an upgrade matrix and a contribution path for independent adapters. Require a second implementation before freezing the protocol.

**Exit:** two independent pilot teams operate for a month. A departing member loses access across queries, live connections and downloads. An independent client passes the compatibility suite. Supported upgrades preserve commitments and citations. A security review addresses the team threat model before broader availability.

## M7. Open ecosystem and 1.0

**Objective:** make a user's history and workflows portable across products, maintainers and hosting choices.

- Stabilize a minimal event, receipt, evidence and budget contract. Ship documented import and export formats with independent readers. Demonstrate a round trip without the original server or a Hub account.
- Support independently maintained harness adapters and worker types through explicit capabilities, signed distribution where appropriate and per-adapter revocation. Third-party code should not need direct database access.
- Explore an optional read-only HF Space over a separately approved, sanitized snapshot. Show its cutoff and never expose the live owner credential. Consider federated or multi-writer work only after a concrete use case cannot be served by one authority.
- Establish maintainership, release cadence, support windows and a process for proposals that change the trust or storage model. Keep the local product viable if every hosted integration disappears.

**1.0 decision:** publish a stable contract only when two independent clients can complete the same handoff, the migration and recovery policy has survived two upgrade cycles, and users can leave with readable history. Team hosting and paid autonomous work may remain experimental or unsupported. Never label unverified spending paths as enforced.

## How to change the plan

At each milestone record the user problem, the evidence collected, the failure cases, what changed and the next decision. Review the later horizons quarterly. Promote only the next actionable slice to GitHub issues. Drop a proposed integration if it does not reduce a measured problem. Keep private trial data out of issues and public artifacts.
