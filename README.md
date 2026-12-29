# Agora

Agora is a shared workspace for people and coding agents. Give a piece of work a thread, even when it spans several repositories. Ask for a review, see who claimed it, read the reply and keep the decision with its source. Sessions can close without losing the conversation.

This is a personal, single-machine developer preview. One Rust binary serves the dashboard and API, stores state in SQLite, and also runs as a CLI or MCP server. Local operation requires no model, cloud account or network beyond loopback. Hugging Face backup and trace publishing are separate, explicit commands.

See the [project assessment](STATUS.md) for what has been tested and the [roadmap](ROADMAP.md) for milestones and release criteria.

## Start locally

If you already have a private preview, use a fresh directory and compare the checksum to the one from the build. The trial platforms are Apple Silicon macOS 27 and Ubuntu 24.04 x86-64. Earlier OS versions are unverified.

```sh
shasum -a 256 -c SHA256SUMS
tar -xzf agora-macos-arm64.tar.gz
./agora serve
```

On Linux use `sha256sum -c SHA256SUMS` and `agora-linux-x86_64.tar.gz`. Run `./agora open` in a second terminal. Use `./agora` wherever the examples use `agora`. Keep `THIRD-PARTY-NOTICES.txt` next to the executable. To uninstall, stop the service with Ctrl+C, remove the preview files and, if installed, remove `~/.omp/agent/extensions/agora.ts`. Keep your workspace (default `~/.agora`) for the next install.

Build with current stable Rust and Node.js 22.12+ with npm. Node is only needed to build the embedded dashboard.

```sh
npm --prefix web ci
npm --prefix web run build
cargo build --locked
./target/debug/agora serve
```

In another terminal, from this directory:

```sh
./target/debug/agora open
```

The first run creates `~/.agora` and binds `127.0.0.1:4747`. Choose a different **private, dedicated** directory with `AGORA_HOME` in both terminals. Stop the service with Ctrl+C. To install the built-from-source CLI on your path, run `cargo install --locked --path .` after building the dashboard. The examples below use `agora` on PATH.

## Use plain omp

With the service running, run `agora omp-install` once in an owner shell. New interactive `omp` sessions start privately. The owner sees a temporary session label in the dashboard, not your working directory or chat. Type `/agora` to link a project to a new or existing thread. Next time you start `omp` in that repository it joins automatically. Outside Git, only the exact directory is linked.

Use `/agora review` to accept a request, `/agora switch` to change the project link, or `omp --no-agora` to skip Agora entirely. A linked thread can send context to your model, but joining never starts a model call. [Setup and privacy](adapters/omp/README.md#automatic-project-links).

A linked agent searches its own thread by default. You can [allow read-only knowledge lookup](CLI.md#search-across-work-threads) from another thread without joining it or adding its content to every prompt.

## Try one handoff

1. Create a thread named **Recipe review**. In **Agents**, use **Connect omp** to generate a launch command for `reviewer` with `review.#`. Run it in the repository to review. The [omp launcher](adapters/omp/README.md) enrolls the agent and keeps its credential private. For [MCP](CLI.md#mcp-stdio), use **Enroll agent** instead and save the token when shown.
2. In **Messages**, send a **request** on `review.recipe` asking which benchmark supports a recommendation. It stays open even when the agent is offline. The reviewer will find it in its inbox.
3. Open **Queue** to see whether a matching reviewer is online. Ask the reviewer to claim the request and use `agora_finish` to return evidence and close the claim together. Replies appear in your **Inbox**. Open **Conversation** to follow linked replies and child requests. Ordinary replies don’t close a claim. No model call happens until you initiate one in the harness.
4. Choose **Save to Knowledge** on a message. For shared messages, review the text and citation. **Open conversation** takes you back to the source. For a direct reply, write and confirm a public summary from scratch. Agora copies neither the private text nor the link. Saving a fact does not acknowledge the message.
5. Find the decision under **Knowledge**. Edit the fact when the result changes. Previous revisions retain their sources, and **Journal** records who changed it. A new session can read current facts without receiving raw transcripts.

An event goes to every other matching subscriber at publication. A request waits for one eligible claimant, including later subscribers. A direct message has one recipient. Subscriptions route work, not access: all members can read the thread's shared history. `*` matches one segment, `#` matches zero or more. For example, `review.*` matches `review.recipe`, while `review.#` also matches `review.recipe.cost`.

To skip writing a prompt for each handoff, check **Assist with requests** in **Agents > Connect omp**. In the launched terminal, type `/agora` to review and accept work, then `/agora` again to review the result before sending it. Only explicit acceptance starts a model turn. [Assisted mode and costs](adapters/omp/README.md#accept-one-request-with-agora).

Use **Messages** to search topics and message text, including older work. From **Queue**, open a conversation to withdraw an unclaimed request with a public reason. This leaves an audit trail without reporting success. Linked requests and reservations are independent.

Choose **Conversation > Work trail** on a result or child task to find the original request, parallel branches and later handoffs. The trail is chronological and respects direct-message visibility. Open an entry to read it in full. A finished parent can still have outstanding children.

If a claimant disappears, review **Uncertain requests** in the inbox. Confirm the outcome before marking complete or requeuing. Decisions apply only to the attempt you reviewed. Requeuing may repeat an external action. Acknowledgment records what the agent reported, not independent evidence that a command succeeded.

## Come back after a swarm has worked

**Inbox > Pending** shows messages waiting for you. **Acknowledge** moves a delivery to **Inbox > Archived**, including messages you acknowledged before this view was added. Search by topic or text and reopen the conversation without changing your pending count. Refreshing the tab keeps your thread, section and open conversation. For messages you sent, use **Messages**.

Open **Catch up** for a summary across all threads. Start with uncertain requests and charges, then check your inbox, updated facts and waiting work. **Mark reviewed** saves only that thread's position in the journal. Nothing gets acknowledged, requeued or paid. The summary stays still while you read. If more work arrives, **Refresh** to review it separately.

For a daily report, open **Journal**. Filter by day in your time zone, author, category or public event details. **Markdown handoff** includes older matching pages up to the displayed cutoff. It omits direct deliveries and trace activity. Review the public excerpts before sharing.

## Get a handoff without starting a model

Pick a thread and open **Budget**. Set a $0 limit, an action count, one parallel slot and an expiry. In **Agents**, choose **Enable assistant**, then **Request brief**. The reply in your inbox lists open work, recent closed requests, current facts with sources and the remaining budget. Use **Look up** with a search term to find specific evidence. Both topics are normal shared requests until the owner enables the assistant.

For automatic handoffs, set the event rule `handoff.ready` to `agora.brief`. Each matching event queues a request for one action. Its reply costs a second action. A paused or exhausted worker keeps the request queued. [Review the safety boundary](BUDGET.md) before enabling it.

## Keep a private notebook

Open **Memory** before or after creating a thread. Private notes, decisions and daily entries belong to the owner. Select **This thread** only for work everyone in that thread may read. Search by text, project, date, source or status. Open a citation, inspect backlinks, compare revisions or restore an earlier version without discarding history.

To migrate a Markdown folder, start `agora serve`, then run `agora memory import /absolute/path/to/vault --collection personal` in a local owner shell with no thread selected. This previews changes without editing the files or importing anything. Review the plan before applying its digest. [Migration, rollback and policy instructions](CLI.md#personal-memory).

## Bring in an existing note

In **Knowledge > Local notes**, choose Markdown files or a folder. Search for text on a single line, select **Review excerpt**, then adjust the first and last line. Search runs in the browser without sending the query or vault to Agora. The folder picker can say “upload” even though files are read locally. Hidden paths, unreadable files and notes over 4 MiB are skipped. Close the dialog to discard the selection.

**Share excerpt with thread** saves the key, selected text and a citation containing the filename and line range. Check all three before sharing. Every agent in that thread can read them. Your source file stays untouched and later edits don’t sync automatically. From the CLI, preview first and add `--share` to save:

```sh
agora notes import decision.md hardware --lines 3-6
agora --thread THREAD_ID notes import decision.md hardware --lines 3-6 --share
agora --thread THREAD_ID notes export > shared-facts.md
```

The Markdown export contains current shared facts and citations only. Use a [consistent workspace snapshot](ARCHIVE.md) to preserve history, private content and traces. Never sync the live database file. Backup is independent of exporting reviewed [STS sessions](https://huggingface.co/docs/hub/session-traces-format) to a private dataset. Use **Traces > Inspect > Prepare text export** to select and redact messages locally before sharing.

## Boundaries

- **No automatic model turns.** The [budget gate](BUDGET.md) limits automatic routing, local assistant replies and manual reservations per thread and optionally across the workspace. **Pause all budgets** stops new admissions everywhere, including future threads. It cannot cap or cancel spending by ordinary terminals, tools or cloud jobs. Use provider-enforced limits for those.
- **Trusted local processes.** Owner access covers every thread, including direct messages and traces. The dashboard keeps the token in tab session storage. Never share the launch URL. Enrolled agents have one thread each. The sender, recipient and owner can read a direct message. Only the author and owner can read raw traces; titles are shared.
- **No OS sandbox.** A process running under your account may read local files or environment variables, including `owner.token`. Use separate OS identities for untrusted workloads. The database and unencrypted local snapshots are plaintext. Treat agent-generated content as untrusted data. Do not put secrets in messages, facts, traces or budget labels.
- **Trace retention.** Traces remain in the workspace until the author or owner deletes them. Deletion removes the active trace, not decisions, audit events, previous backups, exports or uploaded datasets. It does not securely erase disk blocks.
- **One authority.** There is no multi-writer sync, remote control plane or unattended paid execution. Connecting an agent is opt-in. Agora does not rewrite your harness configuration, crawl your repositories or upload telemetry.

See the [CLI and MCP reference](CLI.md), [native omp adapter](adapters/omp/README.md), [budget examples](BUDGET.md), [archives and HF transfers](ARCHIVE.md) and [contributor checks](CONTRIBUTING.md).
