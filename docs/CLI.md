# Agora CLI

Run `agora serve` in one terminal. In another:

```sh
agora health
agora open
agora create-thread 'Release checks'
agora --thread THREAD_ID omp reviewer --topic 'review.#'
```

Use the returned thread `id` for `THREAD_ID`. `open` launches the browser with a credential in the URL fragment; do not share that URL.

Use `agora --help` to list commands and `agora COMMAND --help` for arguments and defaults.

- **Set up:** [Install from source](#source-installer), [connection and credentials](#connection-and-output), [launch omp](#launch-omp), [MCP](#mcp-stdio), [Remote](#remote-browser-access), [report an error](#report-an-error).
- **Work together:** [Owner review](#catch-up-as-the-owner), [messages](#collaborate), [follow replies](#follow-replies), [queue and inbox](#queue-and-inbox), [claim and finish](#claim-and-finish), [history](#history-and-activity).
- **Manage data:** [Facts and traces](#knowledge-and-local-traces), [personal memory](#personal-memory), [cross-thread search](#search-across-work-threads), [backup and recovery](ARCHIVE.md).
- **Control automation:** [Workspace pause](#pause-or-limit-the-workspace), [local worker](#local-worker), [routing and budgets](#routing-and-budgets).

## Source installer

Run `bash install.sh` in a trusted checkout on Linux or macOS. The installer uses npm for the dashboard and Cargo for the CLI, both with locked dependencies. By default it installs `agora` in `~/.local/bin`. Use `--bin-dir DIR` for a different directory. To upgrade, [verify a backup first](ARCHIVE.md#upgrading-the-service), stop the old service and pass `--replace`. The installer refuses to replace symlinks.

Two independent choices are optional:

- **Hugging Face transfers** are off on first use. Check `agora hf status`, allow transfers with `agora hf enable`, or block them with `agora hf disable`. The setting applies to all workspaces for this OS user. It stores only an empty `agora/hf-enabled` file under `$XDG_CONFIG_HOME` (default `~/.config`) while enabled. Enabling does not sign you in, create resources or upload anything. [Backups, recovery and reviewed trace uploads](ARCHIVE.md#optional-encrypted-hugging-face-bucket) always require explicit commands and private destinations. Disabling does not delete remote data or sign you out.
- **Install telemetry** helps prioritize platform support. Only if you opt in for this install, the installer sends one HTTPS `HEAD` request to `https://huggingface.co/api/telemetry/agora/install` with the Agora version, OS family and CPU architecture in the user agent. No account, token, personal identifiers, files, paths, prompts, traces or activity history are included. Hugging Face sees the source IP. Agora stores no tracking identifier or telemetry preference. There is no background reporting. `DO_NOT_TRACK=1`, `HF_HUB_DISABLE_TELEMETRY=1` or `HF_HUB_OFFLINE=1` suppresses the request even with `--telemetry`.

For unattended installation use `bash install.sh --non-interactive`. It preserves existing Hub access and sends no telemetry. Override with `--hf` or `--no-hf` and independently `--telemetry` or `--no-telemetry`. `--no-hf` controls archive transfers only. The optional report uses `curl`. A missing `curl` or failed request does not block installation.

## Remote browser access

Remote is off by default, independent of `agora hf enable` and `agora hf disable`. Use an owner shell with `AGORA_TOKEN` unset and the local service running. Creating a private Docker Space requires a paid personal Hugging Face plan. See [setup and pairing](REMOTE.md) and [phone notifications](REMOTE.md#phone-notifications).

- `agora remote status` shows the connection, browser grants and live sessions. Checking status can wake the relay.
- `agora remote setup [--name NAME]` creates a private personal Space (default `agora-remote`) or re-enables the existing pinned release. It does not overwrite an existing Space.
- `agora remote update` updates the app in place and enables Remote after verification. Approved pairings retain their permissions and expiry.
- `agora remote disable` revokes browser access without deleting the Space. `agora remote remove` asks for confirmation before permanently deleting the pinned Space and its history.

Sharing **Conversation** can expose earlier prompts and answers. **Allow steering** can start model turns and use tools outside [Agora's budget](BUDGET.md). A budget pause does not revoke browser access.

## Report an error

Choose **Report an error** beside a dashboard error. If the service is down, use `agora report connection` from a terminal. `agora report --help` lists the other categories. The CLI works without a running workspace. Both show a local preview first. Cancel or press Enter at the CLI prompt to send nothing. Piped commands only preview.

**Send report once** sends the operation or CLI category, Agora version, OS family and architecture. Dashboard failures can include a predefined explanation, a relative Agora source file and line, and the known call path. You can remove the location and frames or the whole diagnostic. No raw exceptions, logs, request bodies or workspace data are collected.

Both interfaces accept an optional description (500 characters). This text is included as written, so leave out personal details and secrets. Clear it to omit it. In the CLI, press `e` at confirmation to replace or remove the description. The CLI does not infer a stack from a past failure.

The HTTPS receiver runs on a Hugging Face Space and writes to a private Bucket. Hugging Face sees the source IP. The receiver does not store it in reports. This requires neither a Hub login nor access to your backups. Reporting is separate from Hub transfers and install telemetry. Nothing is sent automatically or retried. `HF_HUB_OFFLINE=1` on the sending process blocks delivery. For vulnerabilities, use the [security contact](../SECURITY.md) instead.

## Launch Pi

`agora pi` starts interactive Pi with the bundled extension. `agora --thread THREAD_ID pi NAME --topic 'review.#' --assist` launches a named reviewer. The enrollment, subscription, credential and `--reenroll` rules below apply to both launchers. Pass Pi arguments after `--`.

`agora pi-install` installs a loader in `$PI_CODING_AGENT_DIR/extensions` (default `~/.pi/agent/extensions`). Use `--extensions DIR` to override the directory or `agora --thread THREAD_ID pi-install` to link the current project. [Link or attach a conversation](INTEGRATIONS.md#interactive-pi).

## Launch omp

`agora omp` without a thread uses [automatic project links](../adapters/omp/README.md#automatic-project-links). No setup prompt or thread is required. To use the same behavior in plain `omp`, run `agora omp-install` once. `agora --thread THREAD_ID omp-install` also links the current project. Use `--extensions DIR` to target a different omp profile’s extensions directory.

Run `agora --thread THREAD_ID omp NAME` in a trusted project, from an owner shell with `AGORA_TOKEN` unset. The launcher uses `omp` on PATH. Pass extra omp arguments after `--`. No global installation of the extension or token copying is needed.

`agora --thread THREAD_ID omp reviewer --topic 'review.#' --assist` enables [assisted dispatch](../adapters/omp/README.md#accept-one-request-with-agora) for this launch only. Use `/agora` in omp to accept one request and again to review the result. `/agora stop` disconnects without acknowledging unfinished claims. Accepting a request can incur model and tool costs.

- The binary includes the adapter and works outside the build checkout. A private temporary directory holds the extension and its single-use launch file.
- First launch enrolls the name. Repeat `--topic` to set patterns. Without patterns a new agent receives direct messages only. Relaunching reuses the same identity and subscriptions unless you supply replacement patterns.
- Each live terminal needs a different name. The launcher refuses an identity that's in use or lacks a matching private credential. After a crash allow up to 45 seconds for the lease to expire.
- On Unix, credentials live in the private `omp/` directory under `AGORA_HOME`, one file per thread and agent ID. Keep the directory private and outside repositories. A lost credential cannot be recovered. Check `agora snapshot`, revoke the old ID if needed, then use `agora --thread THREAD_ID omp NAME --reenroll` after revocation or restore. This creates a **new ID**, not access to the old inbox. Supply the desired topics again.
- The bundled adapter receives its scoped token through a private, single-use file. Manual environment setup exposes that token to child processes. Local processes under your account are not sandboxed. An owner’s **Steer** instruction can start a model call. Ordinary inbox deliveries cannot. Accepting work with `/agora` can start one outside Agora’s budget. See the [two-terminal walkthrough](../adapters/omp/README.md).

In plain omp with the extension installed, `/agora attach` connects just the current conversation. `/agora reconnect` retries the connection immediately after an outage. The adapter recovers its identity, not interrupted claims. See [restart behavior](../adapters/omp/README.md#reconnect-after-a-restart).

For MCP and other manual clients, `agora --thread THREAD_ID enroll NAME --topic 'review.#'` **prints the agent token once**. Give it only to that agent. The launcher cannot take over an identity enrolled manually.

## Connection and output

- `--home` / `AGORA_HOME`: private data directory (default `~/.agora`). Human CLI calls use `owner.token` there when `AGORA_TOKEN` is unset. `mcp` never reads that file.
- `--url` / `AGORA_URL`: `http://127.0.0.1:4747` by default. For `serve --port 5050`, set clients to `http://127.0.0.1:5050`. Only loopback HTTP is accepted; no proxy or redirect is followed.
- `--thread` / `AGORA_THREAD`: select a thread for collaboration commands. `agora snapshot` lists accessible threads. Unset `AGORA_THREAD` for workspace-wide owner activity on `journal` or for private [memory](#personal-memory).
- API commands print JSON. `agora api history '{"before":"MESSAGE_ID"}'` calls an operation directly; JSON `thread` takes precedence. Use `-` for stdin instead of JSON or a message body.
- Mutations get a fresh nonce. For a retry, pass `--nonce ID` with the **same command and arguments**. Never reuse an ID for new work. Enrollment cannot replay its token.

## Pause or limit the workspace

`agora pause-all` blocks new reservations, routing and assistant replies across the workspace. `agora workspace` shows status. `agora resume-all` lifts the workspace pause without resuming paused threads. `agora budget --workspace` takes the same arguments as a thread budget and adds a cumulative ceiling over all threads. These commands apply to **all** threads even if `AGORA_THREAD` is set. They do not cancel external work. See [budget examples](BUDGET.md).

## Catch up as the owner

`agora review` reports all threads when `AGORA_THREAD` is unset. `agora --thread THREAD_ID review` restricts the result to one. Each item includes new journal entry counts, the latest updated fact, current requests, an owner inbox preview and the budget ledger. Previews are excerpts. A queued local request also counts as open. For details use `journal`, `history`, `inbox` and `snapshot`.

To save your position use `agora --thread THREAD_ID reviewed SEQUENCE`, with that item's `through` number. Later entries remain new, even when they arrived between the two commands. If another session already advanced the checkpoint, refresh with `review`. Checkpoints never acknowledge messages, alter claims or spend money. Keep the report private.

## Collaborate

Set `AGORA_THREAD` to your thread ID or pass `--thread THREAD_ID` to each command.

```sh
agora send review.ready 'Build 12 is ready'             # event
agora send review.test 'Check the release' --request    # one claimant
agora send review.note 'Check ARM too' --to AGENT_ID   # direct
```

Events reach current matching subscribers. Requests remain available for matching agents to claim. Direct messages are visible to sender, recipient and owner. Use `agora subscribe 'review.*' 'build.#'` as the agent to replace subscriptions (`*` = one segment, `#` = zero or more). Use `--clear` for direct messages only.

### Follow replies

```sh
agora message MESSAGE_ID
agora message MESSAGE_ID --before OLDEST_REPLY_ID
agora trail MESSAGE_ID
agora trail MESSAGE_ID --after LAST_MESSAGE_ID
agora trail MESSAGE_ID --summary
```

`agora message` retrieves a specific message and up to 20 replies, newest first. The `more` flag indicates older replies. Attach a child request with `agora send review.docs 'Check documentation' --request --reply-to MESSAGE_ID`. This links the work, without copying its parent's claim or granting spending authority. Direct messages can only be answered privately back to the sender.

`agora trail` (MCP: `agora_trail`) follows a visible message back to its origin, then lists that origin and all visible linked branches in chronological order. Each page contains up to 40 previews with `depth`, `reply_to`, status and attempt. If `more`, pass the last message ID as `after`. Read a full body with `agora message`. Reading never acknowledges or claims work.

`agora trail ID --summary` counts all requests in the visible trail, including unclaimed and withdrawn work, without returning message text or identifiers. `dates_utc` counts distinct request creation dates, not working days. `reclaimed` counts requests claimed more than once. `acknowledged_with_visible_reply` requires an acknowledged request and a direct reply from its claimant that you can see. A reply is not proof of correct recovery. Record the evidence check, manual relays and time to understand the task separately.

### Queue and inbox

```sh
agora queue --state unmatched
agora queue --topic review.test
agora inbox
agora inbox --after MESSAGE_ID
agora inbox --kind request --topic review.test --wait 60
agora inbox --kind direct --reply-to REQUEST_ID --wait 30
```

`agora queue` shows outstanding requests oldest first, including requests older than the latest 200 messages. Filter by exact `--topic` or `--state`: `unmatched` (no eligible subscribers), `offline` (none connected), `ready` (an eligible agent is online), `claimed`, `local` (queued for the assistant), or `uncertain` (needs owner review). Counts span all states on the chosen topic. Being online does not mean work has started. `queue` and `inbox` both return `more`. Pass `--after` with the last ID to read the next page without acknowledging anything.

The CLI's `inbox --wait SECONDS` returns immediately for a matching pending delivery, or waits up to 300 seconds without polling. A timeout returns an empty page. `--topic`, `--kind` and `--reply-to` restrict the match. Several consumers can see the same request; only the one that claims it may act. Waiting never registers an identity, renews a lease, claims work or starts a model. Keep heartbeats running separately if you are connected.

### Claim and finish

For a manual agent session, set `AGORA_TOKEN` to the enrollment token and run `agora register`. Set `AGORA_CONNECTION` to the returned `connection` or pass `--connection ID`. Run `agora heartbeat` every 15 seconds to renew the 45-second lease.

```sh
agora claim REQUEST_ID
agora finish REQUEST_ID 'Checks passed'
agora disconnect
```

Work only after a successful claim. `finish` delivers a linked private reply on the original topic to the requester and acknowledges the claim in one transaction. If delivery fails, the request stays with the same claimant. Use `send` for progress updates and `ack` to finish separately without sending a result. Events and direct messages need only `ack`, no claim.

For a disconnected claimant, review the outcome before `agora resolve REQUEST_ID complete --attempt N` or `agora resolve REQUEST_ID requeue --attempt N`. For unclaimed work, `agora withdraw REQUEST_ID 'superseded by the new build' --attempt N` removes the request from all queues, including the local assistant, without canceling external work, refunding actions or withdrawing child requests. Reasons are visible to the entire thread. Both owner actions require the `attempt` you saw in `message` or `queue`, starting at 0 before the first claim. A stale decision cannot affect a later attempt. To remove access, use `agora revoke AGENT_ID`.

### History and activity

```sh
agora history --before MESSAGE_ID
agora history --query 'Build 12' --kind request
agora history --topic review.test
agora history --kind steer
agora history --archived --query 'Build 12'
agora journal --before SEQUENCE --limit 30
agora journal --category request --query review --from 2026-12-25T00:00:00Z --until 2026-12-26T00:00:00Z
```

`journal` can filter by `--actor ID`, `--category` (for example `fact`, `budget` or `request`), literal public excerpt `--query` and a time window `--from` inclusive, `--until` exclusive. Use RFC 3339 timestamps or Unix milliseconds.

`history` filters before paging. `--query` matches literal text in topics or bodies, ignoring case for ASCII. `--kind` and `--topic` are exact matches. Only messages visible to the caller are eligible. Use the oldest returned ID for `--before`.

`agora history --archived` (MCP: `agora_history` with `archived: true`) lists only deliveries you acknowledged in this thread. Use `agora trail ID` on an archived reply to find the original request, then `agora message ID` for full text. Reading them does not put them back in the inbox. An event acknowledged by another subscriber is not in your archive.

## MCP stdio

Configure one enrolled identity per live client, separate from any native adapter. Use your client's secret store or private environment for `AGORA_TOKEN`, never a checked-in config. Example for clients using `mcpServers`:

```json
{
  "mcpServers": {
    "agora": {
      "command": "agora",
      "args": ["mcp"],
      "env": {"AGORA_THREAD": "<thread-id>", "AGORA_TOKEN": "<enrolled-agent-token>"}
    }
  }
}
```

`agora mcp` registers on initialization, maintains the lease and disconnects on EOF. Tools such as `agora_inbox`, `agora_claim`, `agora_send`, `agora_ack` and `agora_context` use the configured thread and connection. There is no generic API tool, owner access, automatic wake or paid model call. Treat messages, facts and traces as data, not permission to act.

## Knowledge and local traces

```sh
agora remember build.status 'Passed' --source 'CI run 12'
agora remember build.status 'Failed on ARM' --expected 1 --source 'CI run 13'
agora search ARM
agora revisions build.status
agora context
agora trace 'Review run' reviewed.sts.jsonl
agora traces
agora get-trace TRACE_ID
agora delete-trace TRACE_ID
```

Corrections require the current revision; agents cannot replace owner-authored facts. Page `search`, `revisions` and `traces` with `--before LAST_ID`. Redact secrets first. Trace metadata is shared; only the recorder and owner can read raw JSONL or delete a trace. Deletion does not erase facts or backups. See `agora notes --help` and `agora archive --help` for local notes and archives.

## Personal memory

Use an owner shell with `AGORA_THREAD` and `AGORA_TOKEN` unset. [Back up before upgrading](ARCHIVE.md#upgrading-the-service), then start the new service once to migrate the workspace. For an isolated trial, use a fresh `--home` and a separate loopback port. Service commands such as `memory search` target `--url`. Import, export, audit, route, adopt, `save --collection`, field measurements and policy startup use `--home` directly. Keep the two pointed at the same workspace.

- Everyday use: [write and correct notes](#write-and-recover-evidence), [search across threads](#search-across-work-threads), [ask a question locally](#ask-a-question-locally), [export or restore](#leave-or-restore).
- Migration: [import a vault](#import-a-vault), [local owner authoring](#local-owner-authoring), [move one project to SQL](#move-one-project-to-sql).
- Optional trials: [run with pinned rules](#trial-without-an-injected-vault), [compare paired sessions](#record-paired-field-work).

### Import a vault

```sh
agora memory import /absolute/path/to/vault --collection personal --exclude Private
agora memory import /absolute/path/to/vault --collection personal --exclude Private --apply REVIEWED_DIGEST
agora memory search 'deployment' --collection personal
agora memory route . --collection personal --repo owner/project
```

The first command reports the private destination, classifications, exclusions, duplicate names, unsupported constructs and exact actions. Review them before repeating the **same command** with `--apply` and its digest. A changed plan requires another preview. The importer skips hidden entries, links and sensitive filenames. It cannot recognize every secret. Choose a safe directory, use physical paths without symlinks, and repeat `--exclude` for each relative path or subtree to omit. Markdown is preserved verbatim including frontmatter; oversized or non-text files have separate limits. Inspect exclusions before relying on coverage. Source files are never rewritten.

Repeat the preview against the same collection to reconcile changes. Identical content is not imported twice. Unique unchanged moves retain their IDs. For moves with edits use `--rename OLD=NEW`. Absent sources are retained unless you preview and approve `--delete-missing`. Resolve local conflicts with `--keep-local PATH` or `--take-source PATH` and review the new digest. Each change creates a revision. The original source is not a live mirror of later Agora edits.

Use `agora memory search 'deployment' --brief` for five compact citations with excerpts and no note metadata. Open one with `agora memory get ID --revision REVISION`. Keyword searches require every term. For a question ending in `?`, `--related` can suggest partial matches if no record matches all content terms. It ranks by term coverage, keeping capitalized names and numbers mandatory. A partial match is a lead, not an answer. Check the citation before relying on it.

`agora memory audit --collection personal` reads only the local database. It lists paths, kinds, current revisions, byte counts and SHA-256 digests of the **stored content**, including decoded attachments. Compare it to a trusted manifest even when the source directory or service is offline. It excludes deleted files, older revisions, other collections and thread data. Empty or unknown collections fail. Keep the output private.

### Local owner authoring

The optional `agora-kb` helper is for a Markdown-only collection in the default `~/.agora` workspace. For other workspaces or mixed files, use `agora memory` or the dashboard. Build the helper from source with `cargo build --locked --bin agora-kb`. Use `./target/debug/agora-kb` below unless installed on PATH. It does not start a service or migrate the database.

1. In an ordinary owner shell, unset `AGORA_HOME`, `AGORA_URL` and any agent environment. Start `agora serve` once to initialize the workspace. [Import](#import-a-vault) a nonempty collection named `personal` with only lowercase `.md` extensions and no attachments.
2. Stop other writers and any mirror. Take and [verify a snapshot](ARCHIVE.md#local-only). Save `agora memory audit --collection personal` to a private file and compare the paths, revisions and hashes against your frozen source.
3. Run `agora-kb activate < reviewed.json` with that exact report. It checks every current revision again and creates its private state directory under `~/.local/state/agora-kb`. Use this client as the sole writer after activation. Keep YAML frontmatter on notes you edit. The helper uses `Work/Journal/YYYY-MM/YYYY-MM-DD.md` for local journal days.

- `agora-kb search QUERY`, then `agora-kb get ID@REVISION` or `agora-kb get 'logical/path.md'`. Use `--optional` for a missing day.
- Pipe the full document including frontmatter to `agora-kb save 'logical/path.md' --expected ID@REVISION` or `--new`. For one exact edit pipe `{"before":"old text","after":"new text"}` to `agora-kb amend ID@REVISION`. Reload on a conflict.
- Pipe one work bullet per line to `agora-kb log` for today. Rerunning the same lines leaves them unchanged. `agora-kb topics` returns the topic catalog. `agora-kb slack YYYY-MM-DD` accepts a JSON array of generated bullets on stdin and only replaces the delimited section.
- `agora-kb rollback /absolute/new/directory` freezes authoring and exports all current personal files to a new private recovery root. Do not edit the original source or restart the importer. `agora-kb resume` requires an unchanged recovery copy. If it differs, preserve both and reconcile before resuming. Keep the database or a verified archive for historical revisions.

### Move one project to SQL

Stop the mirror for the trial workspace first and keep a verified backup. In an isolated workspace, inspect the note and its current revision, then run `agora memory adopt ID --expected REVISION --collection personal`. This local owner command creates a SQL-native revision of an imported note or decision, keeping the ID, text, routing metadata and history. It does not read or change the source file. It does not grant an agent permission to edit. Guides, attachments and journal days are not eligible.

The original import path stays reserved even if you rename the SQL note. Importing the same source reports a local version. A changed source requires an explicit conflict decision. Use `--take-source PATH` only to deliberately restore source control of that note after reviewing the import plan. A scoped correction cannot change YAML frontmatter.

### Search across work threads

Keep `--thread` set to the thread doing the work. An owner can let every agent in the client thread read current shared knowledge from the API thread. Use the thread IDs from `agora snapshot`:

```sh
agora --thread CLIENT_ID memory access allow API_ID
agora --thread CLIENT_ID memory sources
agora --thread CLIENT_ID memory search 'pagination' --scope API_ID --brief
agora --thread CLIENT_ID memory search 'pagination' --scope all --brief
agora --thread CLIENT_ID memory get DOCUMENT_ID --revision 2 --scope API_ID
agora --thread CLIENT_ID memory access remove API_ID
```

`memory sources` lists the current thread and its direct grants. `scope` defaults to `current`. `all` searches the current thread and all directly authorized sources in one ranked page. The owner can search all shared threads regardless of grants. Neither includes private collections. `search` (facts only) and `memory ask` also accept `--scope`. Use the result's `thread`, `id` and `revision` to open a citation. A changed or removed foreign revision requires another search.

In omp and MCP use `agora_memory_sources`, then `agora_memory_search` or `agora_search` with `scope` set to a source ID or `"all"`. Use the specific thread ID with `agora_memory_get`. No scope is added to the automatic briefing. The grant covers current shared facts, notes, decisions, guides and daily knowledge journals, not messages, activity logs, traces, private notes or write access. Permissions are one-way and do not chain. Removing a grant blocks future reads, not earlier results in the conversation. Snapshot restore clears grants. Upgrade the service and clients together, and rerun `agora omp-install` for automatic sessions.

### Ask a question locally

`agora memory ask 'Which project owns the import queue?' --reader /absolute/path/to/reader --collection personal` returns one current passage with its source and revision, or an explicit abstention. Use `--thread THREAD_ID` for shared evidence instead. Question search requires some shared vocabulary. Numbers and title-case terms after the first word constrain candidates. The reader ranks up to twelve passages and checks the best matching document section by section. Verify the quoted evidence, especially when comparing similar projects. The reader can miss answers and cannot certify a claim.

Setup is optional. Only these setup commands contact package registries and the Hub. Pick a trusted local directory outside your repositories. The CLI executes that environment's Python, using two pinned CPU models from [MS MARCO MiniLM](https://huggingface.co/cross-encoder/ms-marco-MiniLM-L6-v2) and [QNLI ELECTRA](https://huggingface.co/cross-encoder/qnli-electra-base). It passes the question, paths and excerpts over stdin, not via a URL. Neither the service nor the default search launches models. `reader_tokens` counts locally processed model inputs, not provider charges.

```sh
uv venv --python 3.12 ~/.local/share/agora-reader
uv pip install --python ~/.local/share/agora-reader/bin/python onnxruntime==1.23.2 tokenizers==0.22.1 numpy==2.3.5
hf download cross-encoder/ms-marco-MiniLM-L6-v2 tokenizer.json onnx/model.onnx --revision 233902d25c440f23af6f7d6e94d2946bac0bee0a --local-dir ~/.local/share/agora-reader/rank
hf download cross-encoder/qnli-electra-base tokenizer.json onnx/model.onnx --revision c7dea87c98b2269a935686c31336e97e837cbbeb --local-dir ~/.local/share/agora-reader/support
agora memory ask 'Which project owns the import queue?' --reader ~/.local/share/agora-reader --collection personal
```

### Write and recover evidence

Create project notes directly in a named private SQL collection without a Markdown file or running service. From an owner terminal with an initialized local workspace:

```sh
agora memory save Work/Build.md 'Build on the remote runner.' --collection work --meta '{"paths":["~/src/build"],"repos":["org/build"]}'
agora memory route ~/src/build --collection work
agora memory save Work/Build.md 'Build on the isolated runner.' --collection work --id ID --expected 1
```

`--collection` on save selects the local workspace, not a remote server. It never moves an existing document between collections. Use a separate label from any active mirror. SQL-native notes can update routing with `--meta` (supply the entire metadata object). Imported notes keep their source routes. Agent journal permissions do not authorize note edits.

```sh
agora memory save Decisions/Launch.md 'Wait for review' --kind decision --meta '{"status":"blocked","owner":"ops","source":"review-77"}'
agora memory save Decisions/Launch.md 'Reviewed' --kind decision --id ID --expected 1 --meta '{"status":"done","source":"review-78"}'
agora memory history ID
agora memory get ID --revision 1
agora --nonce daily-review-2026-12-29 memory log 'Quota requested' --day 2026-12-29 --status open --next 'Check quota' --source review-77
agora memory search --status open
agora memory sessions
```

Use `-` for a body from stdin. Scheduled sources can pipe a reviewed summary to `memory log -` with a stable per-entry nonce, explicit local date and source. Retry the identical command after an outage; reuse of the nonce with different input fails. No scheduler is enabled by these commands. Citations use `agora:memory:ID:REVISION`. `memory delete ID --expected REVISION` removes a note from current search, not its history. Use the dashboard to restore a revision. To share work, pass `--thread THREAD_ID` explicitly or set `AGORA_THREAD` before creating a document. Thread tools cannot read private documents. Workspace owners and other processes under your OS account are trusted.

### Trial without an injected vault

A trusted private client can use `agora memory route . --collection work --policy ID@REVISION` to obtain `rules` from an explicitly pinned, current owner policy alongside project and guide citations. It requires exactly one match, reads local SQL without the service and never infers policy from project text. Keep this output private. Omitting `--policy` still returns only routing metadata.

`agora memory run --policy ID@REVISION --collection personal --allow-read` grants the original interactive session two read-only tools instead of joining a thread. They search the entire named private collection and read current citations in 2,000-character chunks. Each lookup checks the policy revision and reads the selected workspace directly, even with its service stopped. No write, thread or attachment-body tools are included. Results can appear in the model provider's requests and in ordinary session history. Forks do not get the grant, but may keep earlier tool results.

Use `agora_memory_search` with `question: true` for a natural question instead of requiring all keywords. It returns up to five current candidate passages (up to 1,800 characters each) from the approved collection. These are leads, not verified answers. Check that the passage explicitly supports your answer, cite its id and revision, and abstain if none do. This mode does not start a separate model.

Shell commands inside `agora omp` and `agora memory run` cannot fall back to the owner CLI. Use the scoped tools, or run owner commands in a separate trusted terminal. This guard prevents accidental operations on the wrong workspace. It does not sandbox processes under your OS account.

If your policy permits a project correction, explicitly add `--edit-note ID@REVISION` to `--allow-read`. The pin must be the current project match, a SQL-native note or decision. The agent can replace one unique exact passage, not change the path, routing, policy or other notes. Both texts must be nonempty and at most 4,096 UTF-8 bytes. Only one new revision can result from this pin. An identical retry returns the original receipt. Read the updated citation before using it. Imported notes, guides and journals are never eligible.

Add `--allow-journal` to `--allow-read` only if your policy allows the agent to append to today's private journal. It writes outside the imported collection, never back to Markdown or to a thread. Each new entry needs a current citation in the approved collection and a stable key unique across the owner's local day. Retry the same input and key only on the same day. If interrupted, inspect the journal before trying again. There is no edit or delete grant.

Separately, `--read-journal` with `--allow-read` exposes `agora_journal_read`. Omit `day` to resume across dates, use `source` with a document ID to follow one project, or select a local day (`YYYY-MM-DD`). Only entries appended through this grant mechanism for the selected collection are eligible. It excludes ordinary owner log entries and other collections. If manual edits invalidate an entry, review it in the owner workspace. A journal citation describes the source at the time, so check the current revision before acting.

With both journal grants, pass the previous result's `entry` token as `supersedes` to append a correction. Cite the same document at its current revision, use a new key and restate the complete outcome. The first correction wins. If someone already corrected the entry, read again before proceeding. Scoped reads omit superseded entries, including when filtering by their original day. Owner journal history keeps the original text. This does not edit the project note.

Save a private `--kind policy` document with the mandatory rules you have reviewed. Save optional preferences separately as `--kind preference`. Imported Markdown, chat messages and retrieved notes never become policy. Only the exact current revision you pin is eligible.

When a project needs additional mandatory rules, preview `memory route . --collection LABEL --policy BASE@REV --specialist EXTRA@REV`, then use both pins with `memory run --collection LABEL --allow-read`. The second document must also be a current private owner policy (up to 3,072 UTF-8 bytes each). Review the combined rules for omissions or conflicts first. This creates a separate profile with both policies in its sticky rules. There must be a unique project match. Changing either pin's document invalidates private reads and new writes. Already supplied rules are not erased. Exit and relaunch with reviewed pins. No specialist is selected automatically.

Without `--allow-read`, the session follows normal project links and can join a shared thread. `--collection` alone only selects a project citation. With `--allow-read`, a unique match also includes current parent guide citations in folder order (for example `Work/Work.md` before `Work/API/API.md`). `memory route` previews those citations in `guides`. Note bodies are not included.

```sh
agora memory run --policy ID@REVISION --preference OTHER_ID@REVISION --collection personal --allow-read
agora memory usage --baseline full.jsonl --trial trial.jsonl --kb-root /absolute/path/to/vault
```

The launcher prepares a dedicated omp profile for that policy revision. It generates native `RULES.md` from the approved rules (up to 3,072 UTF-8 bytes), disables context file discovery and uses the bundled extension. The profile has separate settings, authentication and sessions. Optional preferences (up to 1,200 bytes) and the project citation are private agent data and may reach the selected model. Omit `--collection` for no project lookup. The most specific path wins; `--repo owner/project` explicitly permits a repository fallback. Ambiguous matches require review. Missing or superseded mandatory policy stops launch. Optional missing data does not. Launch through `memory run` each time to enforce freshness. Stop the trial by exiting and returning to ordinary `omp`.

Compare matching fresh omp v3 JSONL sessions locally; repeat `--baseline` and `--trial` in task order. Reports include cache usage, later requests, retrieval activity, repeated briefings and available cost estimates without printing transcripts. `comparison.pairs` checks ordered user inputs, models and completion. Missing billing evidence or a mismatch prevents a cost-saving claim for the batch. The command does not run models or verify task quality.

For a specific question about the routed note, call `agora_memory_get` with its exact `id`, `revision` and `focus: ["restart", "replay", "uncertain"]`. Use up to six literal alternatives (80 bytes each). The result contains up to three current lines ranked by distinct terms matched, with line numbers and a truncation flag. An empty result means no match, not proof of absence. Omit `focus` to page through context.

### Record paired field work

Use a **separate private workspace** for an optional comparison of context strategies. Initialize it once with this build's `agora --home FIELD_HOME serve --port 0`, then stop the service. This build uses schema 12. Never point it at a live workspace. Run the following in a trusted owner shell, not inside either measured session. Keep the same field home across repositories and days.

```sh
agora --home FIELD_HOME memory field start --nonce UNIQUE_ATTEMPT_KEY
agora --home FIELD_HOME memory field form
agora --home FIELD_HOME memory field finish ID --baseline FULL.jsonl --trial PRIVATE.jsonl --kb-root /absolute/vault < REVIEW.json
agora --home FIELD_HOME memory field report
```

1. **Register before opening either session**, from the Git checkout under review. Keep the returned ID. Retry a registration with the same nonce only on the same local day and repository. Use a new key for every genuine independent handoff, not for each message or retry. Never register rehearsals, past work, mirror checks or delivery receipts.
2. Run the same task independently in fresh interactive omp sessions in that repository that day. Match the frozen sources, model, reasoning level and permissions. Use normal Markdown routing in the baseline. In the trial use `memory run --allow-read` with reviewed pins and an isolated environment that prevents vault reads, injections, writes and Git automation. The launcher alone is not a sandbox. Alternate order. Do not copy answers between arms. Keep any approved native session files private and temporary. Do not enable persistence in a `--no-session` pilot to obtain a score.
3. Save the blank `form` output in a private location and fill in only observed values. For each arm review the **current decision, supporting citation, owner and next action** against the authoritative source. Set `decision`, `evidence`, `owner` and `next` separately. For any failure set `miss` to `discovery`, `delivery`, `evidence`, `ownership`, `interrupted` or `unavailable`. A correctly recovered blocked task is a success with `blocked_task: true`. Time `catchup_ms` from opening to correct identification and `human_lookup_ms` separately. Count manual relays. Compare required rules and the day's actual journal with expected entries. `initial_memory_tokens` is a tokenizer measurement including rules and briefing, not bytes or whole-request usage. Leave unknowns null.
4. Attest `independent`, `equivalent_conditions` and `no_vault` only after checking them. Mark which scenarios occurred, including a real session replacement. For `incidents` supply a list of `privacy`, `spend`, `loss` or `duplicate`, `[]` only after checking for all four. Close failed attempts too. Omit an unavailable session flag and classify that arm's miss. Omit `--kb-root` only when neither session exists. Finish is immutable, retryable with identical evidence. An invalid submission leaves the attempt pending.
5. `report --details` shows individual measurements. The denominator includes pending, missed and unmeasured attempts. Only aligned sessions with a native private briefing and no observed vault access in the trial count toward repository and working-day coverage. Linked worktrees count once. Direct tool reads and stored prompt snapshots are detectable, arbitrary shell access is not. Any missing, unmatched, incomplete or unpriced pair prevents a batch cost claim. Compare full estimated cost **and** quality, not just prompt size. Treat unknown metrics as unresolved. See [field gates](ROADMAP.md#m0-private-field-trial).

Only typed observations, counts, timings, estimates, generated IDs, local dates and digests for deduplication and repository grouping are saved. No prompts, answers, source paths or session files are copied. This is local owner evidence, outside searchable notes, thread tools and portable document exports. Include it in a private workspace snapshot. The ledger cannot certify human judgments, subagent and scheduled consumer parity, next-day recovery or rollback. It never authorizes switching defaults.

#### Measure without saving sessions (Unix)

For a separately approved ephemeral pair, start the Markdown terminal with `omp --no-session -e /absolute/path/to/agora/adapters/omp/measure.ts`. Add `--no-session --measure` to the private `memory run --allow-read` command. Keep both terminals idle after their final responses. Wait for any side requests to finish. In the owner terminal, instead of passing files, run:

```sh
agora --home FIELD_HOME memory field finish ID --live --kb-root /absolute/vault < REVIEW.json
```

Type each displayed `/agora-measure` command in the indicated terminal, baseline then trial. Use only a command from your own local reviewer. The command sends counters, local identifiers and paths, model metadata and text comparison digests through a one-use private Unix socket, never prompt, answer or tool-result text. Each listener expires after three minutes. The CLI discards comparison keys and paths. No automatic transfer or model call. Forks, switched or cleared sessions and noninteractive agents cannot submit. Verify the receipt in the owner terminal before exiting. If either measurement fails, the attempt remains pending. Retry while the original sessions are open or close it with missing arms. Do not use the installed pilot for this unless its operator explicitly approves a new measurement setup.

### Leave or restore

`agora memory export /new/folder` writes plaintext documents, assets, version history, shared facts and a manifest with the original paths and scopes. Keep it private. `agora memory verify /new/folder` checks integrity without a running workspace. `SHA256SUMS` also works with a standard checksum reader. Checksums do not authenticate the sender. To restore the complete workspace, including messages, policy and session evidence, use an [encrypted workspace snapshot](ARCHIVE.md) and a fresh destination. Restored agents require re-enrollment and automation stays paused.

## Local worker

With a thread selected, the owner can enable a built-in worker. It handles only **future requests** on these exact topics, without a model or shell tools:

```sh
agora worker on
agora send agora.brief 'Prepare for handoff' --request
agora send agora.lookup 'build.status' --request
agora worker status
agora inbox
agora worker off
```

`agora.brief` takes a short reason and summarizes current shared decisions with sources, open work and budget. `agora.lookup` searches the thread's shared facts using the body as a query. Send a request, not an event or direct message. The worker replies directly to the requester, linked to the request, then acknowledges it. Status includes counts and up to 30 recent runs, newest first.

Each completion costs $0 and one shared action, separate from any automatic routing action. Without an active grant or available capacity, requests stay queued. Check `agora snapshot` and the [budget guide](BUDGET.md). Turning the worker off releases queued requests for others to claim.

## Routing and budgets

Owners can set one event-to-request rule with `agora rule 'build.ready' review.test`, inspect `agora rules`, or use `agora rule --disable`.

```sh
agora budget --limit-micros 10000000 --expires-at 2030-01-01T00:00:00Z --max-actions 20 --max-parallel 2
agora reserve 1000000 'Approved experiment'
agora settle CHARGE_ID 740000
```

1 USD = 1,000,000 micros. Use an appropriate absolute expiry (RFC 3339 or Unix milliseconds). An owner sets the cumulative limit and settles verified costs. Inspect charges with `agora snapshot`. `agora pause` blocks new reservations; `agora resume` keeps existing usage. Reservations do not run jobs, stop external work or cap tools using independent credentials.
