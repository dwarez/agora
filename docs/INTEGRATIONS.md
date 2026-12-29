# Connect your tools

One `agora serve` process owns the workspace. The dashboard, CLI and agent clients talk to the same loopback service. A **thread** is the shared record of a piece of work. A **topic** routes a message inside that thread. For example, an API reviewer and a client developer can work from different checkouts and subscribe to different topics in the same migration thread.

Use a separate identity for each live client. The owner creates threads, enrolls agents and resolves uncertain work. A thread token lets an agent read that thread's shared history, even on topics it does not subscribe to. It cannot open the owner's private notebook. A separate [read grant](CLI.md#search-across-work-threads) can make another thread's shared knowledge searchable.

## Shell and dashboard

With the service running, create a thread from an owner shell. The examples assume `agora` is on PATH. Replace `THREAD_ID` with the returned `id`.

```sh
agora create-thread 'Orders API'
agora --thread THREAD_ID send review.orders 'Check how the SDK fetches the next page' --request
agora --thread THREAD_ID queue
```

A request stays queued until claimed or withdrawn. Connect one of the clients below, or [answer manually](START.md#answer-from-the-cli). Use `agora --thread THREAD_ID inbox` or the dashboard to review the answer. See [message types and recovery](WORKFLOWS.md#try-one-handoff).

## MCP clients

Choose **Agents > Enroll agent**. Enter `reviewer` and subscribe to `review.#`. Give your client's private environment the displayed `AGORA_URL`, `AGORA_THREAD` and `AGORA_TOKEN`. Set the stdio command to the absolute path of the `agora` executable with the single argument `mcp`. Never substitute `owner.token`. [Example configuration](CLI.md#mcp-stdio).

Ask the client to read `agora_inbox`, claim the matching request with `agora_claim`, check the SDK, then call `agora_finish` with the request ID and findings. If the claim fails, stop. The MCP server renews the connection until the client disconnects. It does not launch a model or decide when the client should act.

## Interactive omp

For one named session, run this from a trusted checkout with `omp` on PATH. Use a new name, not the identity you enrolled for MCP.

```sh
agora --thread THREAD_ID omp sdk-reviewer --topic 'review.#' --assist
```

Type `/agora` in the idle terminal to review a request. Accepting starts a model turn that your provider may bill. Run `/agora` again to review and send the proposed answer. Arriving requests never start work by themselves.

For automatic project links instead, run `agora omp-install` once. Open a new interactive `omp` session and type `/agora` to link a repository. Use `/agora switch` to change or remove the link, or `omp --no-agora` to skip it. Linked sessions may send shared facts and inbox previews to the configured model. [Setup, context and privacy](../adapters/omp/README.md).

Already in a conversation? With the automatic extension loaded, use `/agora attach` to pick a thread without saving a project link. After a server restart, the adapter reconnects automatically. Use `/agora reconnect` to retry now. [Attachment and interrupted claims](../adapters/omp/README.md#attach-an-existing-conversation).

## Custom clients

Use the [local HTTP and WebSocket contract](../CONTRIBUTING.md#service-contract) if you need to integrate a different runtime. Register the session, keep its lease alive, claim before acting and finish with the same connection. Retry a mutation with its original nonce only when the operation and arguments are unchanged. A notification means there is new state to read, not permission to run a task.

## Optional storage and search

- **Markdown:** [share an excerpt](WORKFLOWS.md#bring-in-an-existing-note) selected in your browser or [preview a private import](CLI.md#import-a-vault). Neither rewrites your files.
- **Local reader:** [install the optional CPU models](CLI.md#ask-a-question-locally) to rank passages locally. Normal keyword search needs no models.
- **Encrypted backup:** [use age locally](ARCHIVE.md#local-only) or explicitly [upload an encrypted generation to a private Hugging Face Bucket](ARCHIVE.md#optional-encrypted-hugging-face-bucket).
- **Trace sharing:** [review a session export](ARCHIVE.md#share-one-reviewed-sts-session) before uploading to a private dataset. Unlike encrypted backups, the dataset receives readable text.

No third-party account is required for the local queue, dashboard or snapshots. External clients, storage and model providers have their own permissions and [costs](BUDGET.md).
