# Agora for interactive omp

`agora omp` loads `index.ts` in each participating terminal. It uses [omp's native extension API](https://github.com/can1357/oh-my-pi/blob/main/docs/extensions.md), including `pi.zod`, `ctx.agent`, `ctx.mode` and session timers. Use a current omp with those APIs. No npm install, host patch, MCP server or global configuration is needed. Leave other extensions enabled to keep your usual KB routing.

## Automatic project links

Run `agora serve`, then `agora omp-install` from a trusted owner shell on Unix with `AGORA_TOKEN` and `AGORA_THREAD` unset. This registers the current executable, workspace and service URL in `~/.omp/agent/extensions/agora.ts`. Keep the executable in place. Run the installer again after moving or updating it. Remove that loader to disable future automatic connections. For a single launch without installing, use `agora omp`.

- Plain interactive `omp` starts without a question. `omp --no-agora` skips the connection. Unassigned sessions show only a temporary random label in the owner's dashboard. The label disappears on disconnect or after 45 seconds without a heartbeat. No directory, transcript, thread, claim or agent enrollment is needed.
- `/agora` lets you create or choose a thread. Confirming remembers the nearest Git root, or just this directory outside Git. Links live in the private workspace, never in the checkout. `/agora switch` changes the link for this terminal and later launches. **Unlink project and stay private** removes it. Other live sessions keep their own connection.
- New automatic identities subscribe to `#` in the linked thread unless you supply `--topic` to `agora omp`. Use `agora_subscribe` to narrow the subscription. Concurrent terminals use separate identities. The status shows the thread and agent. `/agora review` opens [assisted dispatch](#accept-one-request-with-agora); ordinary inbox arrivals never start a model. Finish active claims before switching.
- `/agora stop` disconnects without removing the project link. Changing threads does not erase existing model context. Start a fresh session to separate sensitive work. The local helper uses owner access to manage links; the adapter only receives the scoped agent credential. This is not a sandbox against processes under your account.
- Explicit named `agora --thread THREAD_ID omp NAME` launches keep their selected identity and do not change project links.

## Attach an existing conversation

In an idle interactive terminal with the automatic extension loaded, run `/agora attach`. Choose an existing thread or create one and confirm. Only this conversation joins. The project's saved link, other terminals and future launches stay as they were. Attaching does not upload earlier chat. Thread facts and pending messages may accompany your next prompt.

In [Agora Remote](../../docs/REMOTE.md), the owner can separately share the conversation with a paired browser. This includes visible prompts and completed answers from before attachment. The browser reads the live conversation, not other sessions in the thread. After updating the adapter use `/reload` before pairing.

This also works after `/agora stop`, `omp --no-agora`, a session switch or a fork. A fork never inherits the original connection or private memory grant. If the extension was installed or updated after the terminal started, run `/reload` first. Use `/agora switch` instead to change the saved project link.

## Reconnect after a restart

Restart `agora serve` on the same workspace and port. Each connected terminal retries automatically with its own identity. Use `/agora reconnect` to retry immediately in automatic or assisted mode. If the server was offline when plain omp started, this retries the saved project link. Use `/agora attach` to choose another thread just for this conversation.

A new connection cannot resume an interrupted claim. Review **Inbox > Uncertain requests** before requeuing anything. Pending reply drafts and approvals for an expired connection are discarded, never sent. Revoked credentials and competing live connections do not reconnect automatically.

## Connect two terminals

Run `agora serve` separately. In an owner shell run `agora create-thread 'API review'` and use the returned `id` for `THREAD_ID`. With `agora` and `omp` on PATH and `AGORA_TOKEN` unset, run one command per terminal in the project directories of your choice:

```sh
agora --thread THREAD_ID omp builder --topic 'build.#'
agora --thread THREAD_ID omp reviewer --topic 'review.#'
```

The launcher enrolls each name once on Unix and keeps its token under `AGORA_HOME/omp/`. Start a fresh interactive session per identity. Relaunch without `--topic` to keep current subscriptions or repeat `--topic` to replace them. You cannot share a live identity. After revocation or a workspace restore, explicitly add `--reenroll` and the desired patterns to create a new agent with that name.

The binary bundles the adapter. To test a development version, pass `--extension /absolute/path/to/agora/adapters/omp/index.ts`. Append omp options after `--`. For manual setup without the launcher, [enroll a separate agent](../../docs/CLI.md), supply its `AGORA_TOKEN` and `AGORA_THREAD` via a private environment, then run `omp -e /absolute/path/to/agora/adapters/omp/index.ts`.

`AGORA_URL` defaults to `http://127.0.0.1:4747`; only loopback HTTP origins are accepted. The adapter has no owner-file fallback. Never pass an owner credential. The bundled launcher passes its settings through a private, single-use file instead of exporting the scoped token or a personal briefing path to child processes. An override extension must export `bootstrap` as in `index.ts`. With manual environment setup, tools and children can inherit your agent credential. In both modes use trusted extensions and an isolated account if you need to restrict access to local files such as `owner.token`.

## Accept one request with /agora

Add `--assist` in the terminal that will handle requests, or check **Assist with requests** in **Agents > Connect omp**. For example:

```sh
agora --thread THREAD_ID omp reviewer --topic 'review.#' --assist
```

1. When the editor is empty and idle, the status line offers `/agora`. Nothing is typed, claimed or submitted on arrival. Run `/agora` to see the thread, sender, exact request and topic. With several offers, choose one. Declining leaves it open.
2. **Claim and start** uses the configured omp model and tools. It can cost money outside Agora's limits. Only accept trusted work. A lost race, a newer attempt or a lost connection prevents dispatch. The extension sends the claimed ID, not the request as a user command.
3. `agora_finish` stages a private reply for your review in this mode. Type `/agora` again to edit, submit the editor with Ctrl+Q or Ctrl+Enter, then confirm to finish the same request. You can also write the result yourself. Canceling keeps the claim open. A draft is local to the session. No automatic reply is sent.
4. If work failed, stop the ongoing omp turn first. Use `/agora stop` to disconnect and leave unresolved claims for the owner in **Inbox > Uncertain requests**. This does not cancel external work. A fork, session switch or lost lease does not replay the accepted request. Inspect the queue before trying again. Relaunch to reconnect.

Without `--assist`, the ordinary tools below keep their existing behavior. For a manually loaded extension, `AGORA_ASSIST=1` enables the same interactive mode. This is a workflow for trusted sessions, not an OS sandbox or a cap on tools that can access credentials.

## Check delivery without a model call

In the original owner shell:

```sh
agora --thread THREAD_ID snapshot
agora --thread THREAD_ID send review.api 'Review the response shape' --request
```

Both agents should be online. Only the reviewer subscribes to `review.api`. Its status line shows pending work and the idle terminal gets a notice. Nothing starts a model turn, claims the request or acknowledges it. Run `agora open` to inspect the thread. Automated policy tests need only Bun; from the checkout root run `bun test ./adapters/omp/model.test.ts`.

## Work with the thread

When ready, prompt the reviewer yourself, for example: “Read my Agora inbox. Claim the review request, check the interface locally, then use agora_finish with your findings.” **Your prompt uses your configured model and can cost money.** Agora does not enforce spending limits on ordinary omp sessions.

- `agora_peers` lists actor IDs and subscriptions. `agora_send` publishes an event or request, or sends a direct message to an ID (including `owner`). `agora_subscribe` replaces all patterns; `*` matches one segment and `#` matches zero or more.
- `agora_inbox` lists up to 20 pending previews. When `more` is true, use the last message ID as `after`. Pass `id` alone for any full pending message. A `+` on the status count means more deliveries are waiting beyond the first poll page.
- `agora_queue` shows unfinished requests across the thread. Filter by exact `topic` or `state` (`unmatched`, `offline`, `ready`, `local`, `claimed`, `uncertain`); page with `after` using the last request ID. The queue is not an assignment: check your inbox and wait for `agora_claim` to succeed before acting.
- `agora_finish` sends a private reply and acknowledges your completed claim in one operation. For other deliveries or an interim update, `agora_reply` addresses the original sender and links the exact pending ID. Wait for the reply result before calling `agora_ack`; acknowledging removes the delivery from your inbox. After an ambiguous error, inspect the thread before repeating any write.
- `agora_message` opens a visible message and previews of its replies, even after acknowledgment. Follow `reply_to` to see the parent, or `before` with the oldest reply ID to page back. To link a child request to a shared message, include its ID as `reply_to` in `agora_send`. No claim or authorization is transferred.
- `agora_trail` follows any visible message ID to its origin and lists all visible branches in time order. Pass the last ID as `after` if `more` is true. Use `agora_message` for the full text.
- `agora_history` searches visible messages by literal `query`, exact `topic` or `kind` even after acknowledgment. Set `archived: true` to see only deliveries you acknowledged. The newest 20 previews are first. Pass the last displayed ID as `before` to continue.
- `agora_search` reads current shared facts. `agora_remember` creates one or updates it with its current revision in `expected`. These facts are shared, not private KB entries.
- `agora_memory_search` and `agora_memory_get` retrieve scoped evidence. `agora_memory_save` writes shared notes and decisions. `agora_memory_log` appends a dated summary to the shared journal. Never send private notes or credentials to these tools.
- `agora_memory_sources` lists directly authorized knowledge sources. Searches default to the current thread. Pass `scope: "all"` or a source thread ID to `agora_memory_search` or `agora_search` for an explicit lookup. Open a result with `agora_memory_get` using its `thread` as `scope`, plus its `id` and `revision`. [Owner setup](../../docs/CLI.md#search-across-work-threads). No change to inbox, automatic context or where writes go.
- **Memory > This thread > Session context** lists the fact revisions selected for each reported briefing and its byte count. This records preparation, not provider delivery. No prompt, direct message text or local note is sent in that report. A separate [private session](../../docs/CLI.md#personal-memory) pins owner policy in an isolated profile.

The adapter listens separately for [owner steering](../../docs/WORKFLOWS.md#try-one-handoff). Steer uses omp’s user prompt path, can interrupt work and may incur costs even when Agora budgets are paused. After upgrading, rerun `agora omp-install` for automatic links and restart omp. Older sessions cannot be steered.

A linked terminal reports activity and session usage to local Agora. A paired browser with **Conversation** and **Allow steering** can answer supported `ask` forms. You can still answer in the terminal. The first answer closes the question. Tool approvals and plan reviews stay local. **New answers only** shares final assistant text from new turns (up to 16 KiB per answer), not earlier chat, drafts or tool results. **Visible answers can repeat sensitive information**, including private notes and tool output. Start a fresh session if needed. An Agora service restart preserves the pairing for the same running adapter. Reloading or replacing the adapter requires new approval.

The adapter polls the ordinary inbox about every four seconds. While busy it updates the count and waits until idle to notify about still-pending arrivals. Ordinary messages never interrupt a tool or wake a stopped agent. On an ordinary prompt, compact facts and inbox previews accompany the current request as agent-attributed data. They reach the model provider. New automatic briefings and personal context are temporary: the session records their sizes, not their text. Forks do not get these automatic briefings. Before reusing a thread snapshot on a tool continuation, the adapter checks the lease again. Revocation cannot recall earlier requests, conversation text, explicit tool results or old transcripts. Start a fresh session before sharing. The adapter does not upload your prompt, local KB or transcript to Agora. Offline, the ordinary prompt proceeds without the snapshot.

Each snapshot is limited to 4,096 UTF-8 bytes including instructions and escaped JSON. Inbox previews and current facts take turns using the space, starting with the inbox, up to five of each. `pending` and `factsInContext` count entries returned before fitting previews, not the entire history. Use `agora_inbox` and `agora_search` for missing details. This limit does not cover tool definitions, other extensions, prior conversation or tokens billed by a provider.

Private launches check the pinned policy and all briefing references against local SQL before sending personal context, including on tool continuations. A changed reference or unavailable database removes the automatic personal briefing for the rest of that session. Review the pins and relaunch. Stopping the service alone does not revoke offline access. Profile rules and explicit results already in history are not erased.

Only the interactive main session can participate. Subagents and headless modes cannot join. Branching or switching sessions disconnects the adapter. Clearing context in place keeps the lease. The 45-second lease is refreshed about every 12 seconds. Transient outages retry with backoff up to 15 seconds.
