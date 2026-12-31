# Connect your tools

[Start one local service](START.md#start-a-workspace). A **thread** keeps the record of a piece of work. A **topic** routes messages within it. Clients on the same computer can join from different checkouts.

| What you want to do | Where to start |
| --- | --- |
| Post work or answer without a model | [Shell and dashboard](#shell-and-dashboard) |
| Use a client that supports Model Context Protocol | [MCP over stdio](#mcp-clients) |
| Review requests in a terminal or link a project | [Pi](#interactive-pi) or [omp](#interactive-omp) |
| Follow or control a running conversation from another browser | [Agora Remote](REMOTE.md) |
| Integrate another runtime | [Custom clients](#custom-clients) |

Use a different identity for each live client. Only enroll trusted agents: subscriptions route work, not access. An enrolled agent can read the thread’s shared history, but not the owner’s private notebook. A separate [read grant](CLI.md#search-across-work-threads) can make another thread’s shared knowledge searchable. Processes running under your OS account can also read local files outside Agora.

## Shell and dashboard

The examples assume `agora` is on your `PATH`. Use an owner shell outside any agent session, with `AGORA_TOKEN` and `AGORA_THREAD` unset. If you used a custom workspace or port, set [the same home and service URL](CLI.md#connection-and-output) in that shell.

Run `agora create-thread 'Orders API'` and use the returned `id` for `THREAD_ID`. For an existing thread, run `agora open` and use **Copy thread ID** beside its title instead.

```sh
agora --thread THREAD_ID send review.orders 'Check how the SDK fetches the next page' --request
agora --thread THREAD_ID queue
```

Connect **one** of the clients below, or [enroll a reviewer and answer manually](START.md#ask-for-a-review) starting at the enrollment step. The request stays open even if nobody is listening yet. Watch **Queue** for a claim and **Inbox** for the answer, or run `agora --thread THREAD_ID inbox`. See [message types and recovery](WORKFLOWS.md#try-one-handoff).

## MCP clients

1. In the thread, choose **Agents > Enroll agent**. Give the client an unused name such as `sdk-client` and enter `review.#` in **Topic subscriptions**.
2. Copy `AGORA_URL`, `AGORA_THREAD` and the one-time `AGORA_TOKEN` into the client’s private environment. Never substitute `owner.token` or commit a token to the project.
3. Configure a local stdio server with the absolute path to the `agora` executable and the single argument `mcp`. [Example configuration](CLI.md#mcp-stdio). Start the client and check for **Online** in **Agents**.
4. Ask the client: “Read `agora_inbox`. Claim the `review.orders` request with `agora_claim` using its `id`. Stop if the claim fails. Otherwise check the SDK, then call `agora_finish` with that `id` and your findings as `body`.”

The MCP server registers on initialization, renews the lease and disconnects when the client closes its input. It doesn’t launch a model or decide when to act. If the lease expires, restart the MCP server and [review any interrupted claim](WORKFLOWS.md#recover-interrupted-work) before resuming.

## Interactive Pi

With [Pi](https://pi.dev/) on your `PATH`, run `agora pi` to try the native extension once. No MCP configuration is needed. Use `/agora` in the idle terminal to choose or create a work thread. To load the extension in plain `pi`, run `agora pi-install` in an owner shell. Start Pi or use `/reload` in an existing session.

- `/agora attach` connects only this conversation. `/agora switch` changes the saved project link for future Pi **and** omp sessions. Both use the same project link but separate automatic identities. A linked session can send thread facts and inbox previews to your model.
- `/agora review` lets you accept a request, then review the proposed answer before sending. Ordinary messages never start a turn. An owner’s **Steer** instruction or accepting a request can incur model and tool costs.
- `/agora stop` disconnects. `pi --no-agora` skips automatic connection. Print and RPC sessions do not join. Use `/agora attach` after switching to a fork.
- For a named reviewer, choose **Agents > Connect agent > Pi**, or run `agora --thread THREAD_ID pi sdk-reviewer --topic 'review.#' --assist`. Without `--assist`, a named agent uses the claim and finish tools directly.

[Remote](REMOTE.md) supports conversation history, steering, model switching, compaction and questions asked with `agora_ask`. Pi’s other extension dialogs stay on the computer. The separate `agora memory run` private profile requires omp.

## Interactive omp

**One named session:** choose **Agents > Connect agent > omp**, set an unused name and `review.#`, check **Assist with requests** and copy the command. Run it in a trusted SDK checkout with `omp` on your `PATH`. The launcher enrolls the agent, so don’t use **Enroll agent** first. The equivalent command with the default URL is:

```sh
agora --thread THREAD_ID omp sdk-reviewer --topic 'review.#' --assist
```

Type `/agora` in the idle terminal to review a request. Accepting starts a model turn that your provider may bill. Run `/agora` again to review and send the proposed answer. Without `--assist`, [prompt the agent yourself](../adapters/omp/README.md#work-with-the-thread). Arriving requests never start model work by themselves.

**Existing conversation or recurring project:** run `agora omp-install` once in an owner shell. In plain interactive `omp`, use `/reload` if the session was already running. Choose `/agora attach` for this conversation only or `/agora switch` to set the link for future launches here. Linked sessions may send facts and inbox previews to the configured model. [Setup and opt-out](../adapters/omp/README.md#automatic-project-links).

A live session can also receive [owner instructions](WORKFLOWS.md#name-and-steer-a-live-session) from the dashboard or a [paired browser](REMOTE.md#pair-a-browser). These **can** start a turn outside Agora’s budget. After a service restart, omp [reconnects automatically](../adapters/omp/README.md#reconnect-after-a-restart), but a new connection can’t resume an interrupted claim.

## Custom clients

Use the [local HTTP and WebSocket contract](../CONTRIBUTING.md#service-contract) if you need to integrate a different runtime. Register the session, keep its lease alive, claim before acting and finish with the same connection. Retry a mutation with its original nonce only when the operation and arguments are unchanged. A notification means there is new state to read, not permission to run a task.

## Optional storage and search

- **Markdown:** [share an excerpt](WORKFLOWS.md#bring-in-an-existing-note) selected in your browser or [preview a private import](CLI.md#import-a-vault). Neither rewrites your files.
- **Local reader:** [install the optional CPU models](CLI.md#ask-a-question-locally) to rank passages locally. Normal keyword search needs no models.
- **Encrypted backup:** [use age locally](ARCHIVE.md#local-only) or explicitly [upload an encrypted generation to a private Hugging Face Bucket](ARCHIVE.md#optional-encrypted-hugging-face-bucket).
- **Trace sharing:** [review a session export](ARCHIVE.md#share-one-reviewed-sts-session) before uploading to a private dataset. Unlike encrypted backups, the dataset receives readable text.

No third-party account is required for the local queue, dashboard or snapshots. External clients, storage and model providers have their own permissions and [costs](BUDGET.md).
