# Agora roadmap

Proposed direction, 29 December 2026. Start with the [current assessment](STATUS.md). The private trials and local preview are tracked in GitHub. Later horizons describe the decisions we expect to face, not release dates or promised features.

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
- Assisted omp dispatch. Offer one exact request in an opted-in idle terminal. Show its origin and destination. Accepting should claim the work before starting it. Preserve an unsent draft and let people decline. Offer a reviewed result linked to the claim. A notification alone never sends a prompt.
- Use the existing handoff workflow as a baseline. Record timings and counts locally, not raw transcripts. Measure from opening the workspace to correctly identifying what to do next.

**Proposed gate:** at least 8 of 10 independent recoveries without a manual relay, fewer manual relays than the baseline, and median catch-up under two minutes. Record the baseline and both denominators. Ten observations are an early product decision, not a population estimate. Any privacy breach, unexpected spend, silent loss or duplicate external effect blocks progress regardless of the median.

**If the trial fails:** classify misses as discovery, delivery, missing evidence or unclear ownership. Fix the most frequent cause and repeat the same trial. Do not mask a retrieval problem with additional model calls.

## M1. Local v0.1

**Objective:** deliver one understandable workflow on a clean machine with no Hub account, hosted database or model key. Users who opt into [Agora Remote](#m11-agora-remote) can also follow and steer an existing agent session from a paired browser.

1. Install and first use. Ship checksummed macOS arm64 and Linux x86-64 candidates. Explain what is embedded, where data lives, which dependencies are optional, how to stop the service and how to uninstall it without losing data.
2. Recovery. Exercise upgrade and rollback against realistic synthetic data. Restore a previous snapshot after an interrupted backup. Keep old credentials revoked, ambiguous requests visible, held money reserved and automation paused until a human decides.
3. Publication review. Choose a license, clear bundled asset rights, review history and packaged files, provide security reporting instructions, and state what local accounts can read. Make the release candidate reproducible from a tagged source revision. Publish only after an explicit decision.

**Exit:** an independent tester on each supported platform completes a handoff, archives the answer and retrieves it within 15 minutes without maintainer help. A fresh-home restore passes. CI runs against the candidate, including the extracted binary. A user can explain which costs are capped and which are not.

**Outside v0.1:** mandatory HF setup, public servers, live multi-writer sync, unattended paid models, a custom agent runtime or replacing an entire notes vault.

### M1.1 Agora Remote

**[v0.1 goal](REMOTE.md):** start work in a local omp session, leave the desk, open a paired phone browser over cellular, see what the agent is doing, redirect it and read its answer in the same conversation. Returning to the terminal should require no handoff. The computer must be awake and connected. The phone needs no app, VPN or model credentials.

#### What the owner sees

1. On the computer, choose **Enable remote access**. Connect a private Hugging Face Space in your own account. Review the destination, access and cost before creating anything. This is separate from backups, trace uploads and telemetry.
2. Scan a one-time QR code or pair another browser by code. Sign in to HF, compare the pairing prompt on both screens and approve locally. Choose the work threads, which sessions to share and whether this browser can steer. Start with view access only.
3. On the phone, open a work thread and choose a live session. See its last update, current activity, latest shared answer and whether it needs you. A notification or saved link must open that exact thread and session, never a global inbox or a different session with the same name.
4. Send a follow-up to an idle agent or steer a busy one. Watch the instruction move from accepted locally to picked up by omp. Read the resulting answer when available. If a local approval is required, show that explicitly.
5. On the computer, see connected browsers and their permissions. Revoke a lost device or turn Remote off without stopping local work.

#### Where the trust lives

The local Agora service owns the workspace and opens an outbound HTTPS connection to the user's Space. The browser connects to the same Space. The Space serves the mobile client and forwards only Agora session events and commands. No inbound port, general HTTP forwarding, shell, workspace replica, transcript store or hosted Agora account. The local dashboard and owner credential stay on the computer.

HF login limits who can reach the app. It cannot grant local control. A private Space can have collaborators, and a protected Space has a public app. Require a private, personal Space and a separately paired browser. Check both the device grant and the live session on the host for every read and action. Never send the owner token to the browser or the Space. Keep HF provisioning credentials out of the running Space.

Use an established authenticated encrypted channel between the paired browser and host. Keep only bounded, short-lived encrypted frames in relay memory. HF can still observe traffic metadata. The Space supplies the browser code, so a malicious deployment could read what the browser sees or act on its behalf. Pin the reviewed client release, check for changes and suspend access on unexpected deployment or visibility changes. Document this trust assumption before pairing.

Steering gives the browser the practical power of typing into that agent, including its tools, files and provider costs outside Agora's budget. Explain that when granting control. Keep approval prompts, permission changes and new agent launches local for v0.1. Revocation blocks further access but cannot undo work already started.

#### Milestones and acceptance tests

**R0. Prove the private Space path before building the UI.** Confirm the narrow agent application is permitted under [HF's platform policy](https://huggingface.co/content-policy#restricted-content), which restricts unauthorized remote management and proxies used to bypass restrictions. Check [Space visibility, plan requirements and sleep](https://huggingface.co/docs/hub/spaces-overview). Docker Space creation currently requires a paid plan even though CPU Basic has no hourly charge. Do not silently select paid hardware or relax visibility.

- With approval, use a disposable private Docker Space and synthetic events. Test HF sign-in from mobile Safari and Chrome, host authentication with minimum permissions, a browser-to-host round trip, sleep, wake and rebuild. Try authenticated streaming first; test bounded HTTPS polling if streaming fails.
- **Pass:** the owner can exchange a synthetic status and receipt across two networks without exposing a port or pasting a token into the phone. Anonymous and unrelated HF accounts cannot open the app. Record cold-start and warm round-trip times separately. If policy or private browser access fails, stop and revisit hosting before sending real data.

**R1. Pair and revoke a browser.** Implement locally confirmed, expiring, single-use pairing. Bind grants to one browser, allowed threads, sessions and actions. Show a device list, expiry, last connection and a local off switch. Keep setup and recovery available on both macOS and Linux.

- **Pass:** an unpaired collaborator, copied link, reused pairing code, expired device and revoked open tab get no session data or control. Revocation survives a restart. No credentials or message bodies appear in relay logs, URLs or persistent storage. Remote disabled generates no relay traffic.

**R2. Follow a session on mobile.** Reuse the dashboard's thread navigation and session identity. Add the missing return path from the omp adapter: idle, working, waiting for local input, finished, disconnected and last confirmed update. Let the owner explicitly share visible assistant replies from that point onward. Keep a bounded replay window locally, show gaps and render replies as untrusted text. Exclude previous conversation history, hidden context, raw tool output, private memory and unlinked sessions. Warn that visible replies can themselves contain sensitive data.

- **Pass:** run two sessions in different threads. A phone granted only one sees its changing status and answer, never the other thread's name or events. Lock and reopen the phone, switch networks and recover the same session without duplicate replies. A closed terminal shows as disconnected.

**R3. Steer the exact conversation.** Reuse [owner steering](WORKFLOWS.md#try-one-handoff) behind a narrow local permission check. Bind each instruction to its device, thread, session and current connection, with an expiry and stable operation ID. Deduplicate locally. Show accepted, picked up, expired or uncertain separately from agent completion. Never queue offline instructions for a later session or automatically retry an ambiguous submission.

- **Pass:** an idle follow-up starts one turn; a busy correction reaches the same conversation. A double tap, lost receipt, reconnect, service restart, fork or replacement session never starts a duplicate turn or redirects the instruction. A view-only browser cannot steer. A stale browser must refresh the session before sending again.

**R4. Make it installable and prove it away from the desk.** Package the reviewed Space app with a guided setup, status, disable and removal flow. Explain what happens when the computer sleeps, the Space is waking or a local decision blocks work. Add repeatable local tests with disposable workspaces and keep live HF trials separate from CI credentials.

- **Release test:** pair once at the desk. On a real phone with Wi-Fi off, open the saved link, find the right thread, redirect a busy session and read its answer. Lock the phone, reconnect, send one idle follow-up and verify both instructions in the original terminal. Revoke the phone while connected. Repeat on iOS Safari and Android Chrome, covering macOS and Linux hosts.
- **Targets:** first pairing within five minutes once the Space is running; on a warm connection, 95% of 20 steering attempts acknowledged by the local service within two seconds. Count timeouts as misses. Record model response time separately. Any cross-thread exposure, unauthorized action or duplicate turn blocks release. A clean local install without HF must still pass.

**Later:** remote answers to interactive approval prompts, cancellation with confirmed outcomes, new session creation, push notifications and other harnesses. Remote control of one live session does not require the multi-machine replication work in M5.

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

Use [Storage Buckets](https://huggingface.co/docs/hub/storage-buckets) for optional encrypted backup generations. First validate the existing CLI with an explicitly authorized disposable private Bucket. Interrupt an upload, remove a completion record, reject a wrong identity and restore the preceding trusted generation on a clean machine. Then consider scheduled backups, retention, recovery-key rotation and a last-success indicator. A missed notification must be recoverable by listing generations.

**Exit:** three independent restores match the recorded cutoff and integrity checks. No plaintext workspace or identity leaves the machine. A user can recover while the original service is unavailable. Backup failure never blocks local messages. A later sync proposal must specify ownership and conflict handling; do not copy a live SQLite database between writers.

### M3.3 Reviewed trace datasets

Use the [HF session trace format](https://huggingface.co/docs/hub/session-traces-format) for selected examples. Verify a text-only export against its digest, upload it to an explicitly approved private dataset and inspect the resulting session. Keep the review and publication actions distinct. Provide a locally inspectable record of exactly what was sent, to whom and under which consent.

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
