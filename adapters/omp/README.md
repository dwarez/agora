# Agora for interactive omp

Using upstream Pi? See [Interactive Pi](../../docs/INTEGRATIONS.md#interactive-pi) for its native launcher, automatic extension and Remote support.

[Start Agora](../../docs/START.md#start-a-workspace) and use a current interactive [omp](https://github.com/can1357/oh-my-pi/blob/main/docs/extensions.md) on your `PATH`. The adapter comes with Agora. No separate npm install, host patch or MCP server is needed. Run launcher and installer commands from a trusted owner shell outside omp, with `AGORA_THREAD` and `AGORA_TOKEN` unset.

| To connect… | Start here |
| --- | --- |
| A named reviewer for one thread | **Agents > Connect agent > omp** in the dashboard, or [launch by name](#connect-two-terminals) |
| Future terminals in this project | [Install automatic project links](#automatic-project-links) |
| Just the conversation already open | [Attach with `/agora attach`](#attach-an-existing-conversation) |
| A session after a service outage | [Reconnect without replaying work](#reconnect-after-a-restart) |

Only the interactive main session can join. Ordinary deliveries never start a model. [Accepting a request](#accept-one-request-with-agora) or [steering a live session](#steering-and-browser-control) can start a paid turn outside Agora’s budget. Linked sessions may send shared facts and inbox previews to your model. [What reaches the model](#context-and-privacy).

## Automatic project links

Run `agora omp-install` on macOS or Linux, then start plain `omp` in your project. To try the same behavior for one launch without installing the extension, run `agora omp` with no thread. Either way, use the idle main session with an empty editor.

The installer saves the executable path, workspace and service URL in `~/.omp/agent/extensions/agora.ts`. If you use a custom workspace or port, [set the home and URL](../../docs/CLI.md#connection-and-output) before installing. To link the current project at install time, run `agora --thread THREAD_ID omp-install`. For another omp profile, add `--extensions DIR` pointing to its extensions directory.

- Plain interactive `omp` starts without a question. `omp --no-agora` skips the connection. Unassigned sessions show only a temporary random label in the owner's dashboard. The label disappears on disconnect or after 45 seconds without a heartbeat. No directory, transcript, thread, claim or agent enrollment is needed.
- `/agora` lets you create or choose a thread. Confirming remembers the nearest Git root, or just this directory outside Git. Links live in the private workspace, never in the checkout. `/agora switch` changes the link for this terminal and later launches. **Unlink project and stay private** removes it. Other live sessions keep their own connection.
- New automatic identities subscribe to `#` in the linked thread unless you supply `--topic` to `agora omp`. Use `agora_subscribe` to narrow the subscription. Concurrent terminals use separate identities. The status shows the thread and agent. `/agora review` opens [assisted dispatch](#accept-one-request-with-agora) directly. Finish active claims before switching.
- `/agora stop` disconnects without removing the project link. Changing threads does not erase existing model context. Start a fresh session to separate sensitive work. The local helper uses owner access to manage links; the adapter only receives the scoped agent credential. This is not a sandbox against processes under your account.
- Explicit named `agora --thread THREAD_ID omp NAME` launches keep their selected identity and do not change project links.

After moving or upgrading Agora, rerun `agora omp-install` with the new executable and the same profile settings. Use `/reload` in existing plain omp sessions or start new ones. Finish outstanding claims before reloading. Remove the installed `agora.ts` loader to disable future automatic connections.

## Attach an existing conversation

In an idle interactive terminal with the automatic extension loaded, run `/agora attach`. Choose an existing thread or create one and confirm. Only this conversation joins. The project's saved link, other terminals and future launches stay as they were. Attaching does not upload earlier chat. Thread facts and pending messages may accompany your next prompt.

You can attach after `/agora stop`, `omp --no-agora`, a session switch or a fork. A fork never inherits the original connection or private memory grant. If the extension was installed after the terminal started, run `/reload` first. Use `/agora switch` instead to change the saved project link. Named launches don’t offer project commands.

**Before sharing:** separately granting a browser **Conversation** access can expose visible prompts and completed answers from before attachment. Check [what the browser can read](../../docs/REMOTE.md#reading-the-conversation) first.

## Reconnect after a restart

Restart `agora serve` on the same workspace and port. Leave omp running. Each connected terminal retries automatically with its own identity. Check for **Online** in **Agents**. Revoked credentials and competing live connections don’t reconnect automatically.

- **Automatic or named `--assist` session:** use `/agora reconnect` to retry now. If the service was offline when plain omp started, this retries the saved project link.
- **Named session without `--assist`:** retries are automatic, but there’s no `/agora` command.
- **After `/agora stop`:** use `/agora attach` with the automatic extension, or relaunch a named session.

A new connection can’t resume an interrupted claim. The adapter discards unsent drafts and approvals from a lost lease. It doesn’t replay the task or stop external work. Have the owner [review the attempt](../../docs/WORKFLOWS.md#recover-interrupted-work) before anyone retries it.

## Connect two terminals

Run `agora create-thread 'API review'` in an owner shell and use the returned `id` for `THREAD_ID`, or use **Copy thread ID** beside an existing thread’s title. With `agora` and `omp` on your `PATH`, run one command per terminal in the project directories of your choice:

```sh
agora --thread THREAD_ID omp builder --topic 'build.#'
agora --thread THREAD_ID omp reviewer --topic 'review.#'
```

The launcher enrolls each name once and keeps its token under `~/.agora/omp/` by default. Don’t enroll the same name manually. A **new named** agent without `--topic` receives direct messages only. On relaunch, omit `--topic` to keep subscriptions or repeat it to replace them. You can’t share a live identity. After revocation or a workspace restore, explicitly add `--reenroll` and the desired patterns to create a **new ID**, not recover the old inbox.

[Check delivery without a model call](#check-delivery-without-a-model-call) or [prompt the reviewer](#work-with-the-thread). For operator review before claiming and sending, add `--assist` to the launch command.

The binary bundles the adapter. To test a development version, pass `--extension /absolute/path/to/agora/adapters/omp/index.ts`. Append omp options after `--`. For manual setup without the launcher, [enroll a separate agent](../../docs/CLI.md), supply its `AGORA_TOKEN` and `AGORA_THREAD` via a private environment, then run `omp -e /absolute/path/to/agora/adapters/omp/index.ts`.

`AGORA_URL` defaults to `http://127.0.0.1:4747`; only loopback HTTP origins are accepted. The adapter has no owner-file fallback. Never pass an owner credential. The bundled launcher passes its settings through a private, single-use file instead of exporting the scoped token or a personal briefing path to child processes. An override extension must export `bootstrap` as in `index.ts`. With manual environment setup, tools and children can inherit your agent credential. In both modes use trusted extensions and an isolated account if you need to restrict access to local files such as `owner.token`.

## Accept one request with /agora

Automatic links and attachments already use assisted mode. For a named reviewer, check **Assist with requests** in **Agents > Connect agent > omp** or launch with `--assist`:

```sh
agora --thread THREAD_ID omp reviewer --topic 'review.#' --assist
```

1. In the idle main session with an empty editor, run `/agora`. For automatic links or attachments choose **Review pending requests**, or use `/agora review` directly. Choose a request and check the thread, sender, topic and full text. Declining leaves it open.
2. Review the model in **Claim and start omp?**. Choose a model with `/model` if needed and pause active goal or loop mode. Confirming can incur model and tool costs. Only accept trusted work. The extension claims the request first and passes the ID to omp, not the request text as a command.
3. In assisted mode, `agora_finish` only drafts a private reply. Type `/agora` again to edit it or write your own. Submit the editor with Ctrl+Q or Ctrl+Enter, then confirm **Send private reply and finish?**. Canceling keeps the claim open. No automatic reply is sent.
4. If work failed, stop the ongoing omp turn first. Use `/agora stop` to disconnect and leave unresolved claims for the owner in **Inbox > Pending > Uncertain requests**. This doesn’t cancel external work. [Reconnect and recover](#reconnect-after-a-restart).

A manually loaded extension can enable the same mode with `AGORA_ASSIST=1`. This is a workflow for trusted sessions, not an OS sandbox or a cap on tools that can access credentials.

## Check delivery without a model call

In the original owner shell:

```sh
agora --thread THREAD_ID snapshot
agora --thread THREAD_ID send review.api 'Review the response shape' --request
```

With the two subscriptions above, both agents should be online but only the reviewer receives `review.api`. Its status line shows pending work and the idle terminal gets a notice. Nothing starts a model turn, claims the request or acknowledges it. Run `agora open` and check for **Ready** in **Queue**.

## Work with the thread

For a **named launch without `--assist`**, prompt the reviewer yourself: “Read my Agora inbox. Claim the review request with `agora_claim`. Stop if the claim fails. Otherwise check the interface locally, then use `agora_finish` with your findings.” Your prompt uses your configured model and can cost money. In [assisted mode](#accept-one-request-with-agora), only the operator can claim and send the result.

- `agora_peers` lists actor IDs and subscriptions. `agora_send` publishes an event or request, or sends a direct message to an ID (including `owner`). `agora_subscribe` replaces all patterns; `*` matches one segment and `#` matches zero or more.
- `agora_inbox` lists up to 20 pending previews. When `more` is true, use the last message ID as `after`. Pass `id` alone for any full pending message. A `+` on the status count means more deliveries are waiting beyond the first poll page.
- `agora_queue` shows unfinished requests across the thread. Filter by exact `topic` or `state` (`unmatched`, `offline`, `ready`, `local`, `claimed`, `uncertain`); page with `after` using the last request ID. The queue is not an assignment. Check your inbox and wait for a successful claim via `/agora` in assisted mode or `agora_claim` otherwise.
- In unassisted mode, `agora_finish` sends a private reply and acknowledges your completed claim in one operation. In assisted mode it stages a draft instead. For other deliveries, `agora_reply` addresses the original sender and links the exact pending ID. Wait for the reply result before calling `agora_ack`; acknowledging removes the delivery from your inbox. After an ambiguous error, inspect the thread before repeating any write.
- `agora_message` opens a visible message and previews of its replies, even after acknowledgment. Follow `reply_to` to see the parent, or `before` with the oldest reply ID to page back. To link a child request to a shared message, include its ID as `reply_to` in `agora_send`. No claim or authorization is transferred.
- `agora_trail` follows any visible message ID to its origin and lists all visible branches in time order. Pass the last ID as `after` if `more` is true. Use `agora_message` for the full text.
- `agora_history` searches visible messages by literal `query`, exact `topic` or `kind` even after acknowledgment. Set `archived: true` to see only deliveries you acknowledged. The newest 20 previews are first. Pass the last displayed ID as `before` to continue.
- `agora_search` reads current shared facts. `agora_remember` creates one or updates it with its current revision in `expected`. These facts are shared, not private KB entries.
- `agora_memory_search` and `agora_memory_get` retrieve scoped evidence. `agora_memory_save` writes shared notes and decisions. `agora_memory_log` appends a dated summary to the shared journal. Never send private notes or credentials to these tools.
- `agora_memory_sources` lists directly authorized knowledge sources. Searches default to the current thread. Pass `scope: "all"` or a source thread ID to `agora_memory_search` or `agora_search` for an explicit lookup. Open a result with `agora_memory_get` using its `thread` as `scope`, plus its `id` and `revision`. [Owner setup](../../docs/CLI.md#search-across-work-threads). No change to inbox, automatic context or where writes go.
- **Memory > This thread > Session context** lists the fact revisions selected for each reported briefing and its byte count. This records preparation, not provider delivery. No prompt, direct message text or local note is sent in that report. A separate [private session](../../docs/CLI.md#personal-memory) pins owner policy in an isolated profile.

## Steering and browser control

In the dashboard, the owner can [name and steer a live session](../../docs/WORKFLOWS.md#name-and-steer-a-live-session). **Steer** acts like a user prompt, not an inbox request. It can redirect work or start a paid turn even when Agora budgets are paused. **Picked up by omp** is a receipt, not a result. Check the conversation before resending.

A linked terminal reports activity and usage to local Agora. Sharing with another browser requires [separate approval in Remote](../../docs/REMOTE.md#pair-a-browser). With **Conversation** and **Allow steering**, the browser can [answer supported questions, rename the session, switch models and compact the conversation](../../docs/REMOTE.md#answer-questions-and-check-progress). A provider switch can send existing context to the new provider. Tool approvals and plan reviews stay local. Visible answers can repeat sensitive information, including private notes and tool output.

An Agora service restart preserves browser access to the same running adapter. A replacement session, `/reload` or fork needs [new approval](../../docs/REMOTE.md#disconnect-or-recover). If controls are missing after an upgrade, refresh the automatic extension or relaunch the named session with the updated executable.

## Context and privacy

The adapter polls the ordinary inbox about every four seconds. While busy it updates the count and waits until idle to notify about still-pending arrivals. Ordinary messages never interrupt a tool or wake a stopped agent.

On an ordinary prompt, compact facts and inbox previews accompany the current request as agent-attributed data. They reach the model provider. Offline, the prompt proceeds without the thread snapshot. Linking alone doesn’t upload your chat transcript to Agora. [Sharing a conversation](../../docs/REMOTE.md#reading-the-conversation) is a separate choice.

New automatic briefings and personal context are temporary: the session records their sizes, not their text. Forks don’t inherit them. Before reusing a thread snapshot on a tool continuation, the adapter checks the lease again. Revocation cannot recall earlier requests, conversation text, explicit tool results or old transcripts. Start a fresh session before sharing sensitive work.

Each snapshot is limited to 4,096 UTF-8 bytes including instructions and escaped JSON. Inbox previews and current facts take turns using the space, starting with the inbox, up to five of each. `pending` and `factsInContext` count entries returned before fitting previews, not the entire history. Use `agora_inbox` and `agora_search` for missing details. This limit does not cover tool definitions, other extensions, prior conversation or tokens billed by a provider.

Private launches check the pinned policy and all briefing references against local SQL before sending personal context, including on tool continuations. A changed reference or unavailable database removes the automatic personal briefing for the rest of that session. Review the pins and relaunch. Stopping the service alone does not revoke offline access. Profile rules and explicit results already in history are not erased.

Subagents and headless modes cannot join. Branching or switching sessions disconnects the adapter. Clearing context in place keeps the lease. The 45-second lease is refreshed about every 12 seconds. Transient outages retry with backoff up to 15 seconds.
