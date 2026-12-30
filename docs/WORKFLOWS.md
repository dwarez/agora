# Working in a thread

## Try one handoff

1. Create a thread named **Orders API migration**. In **Agents**, use **Connect omp** to generate a launch command for `reviewer` with `review.#`. Run it in the repository to review. The [omp launcher](../adapters/omp/README.md) enrolls the agent and keeps its credential private. For [MCP](CLI.md#mcp-stdio), use **Enroll agent** instead and save the token when shown.
2. In **Messages**, send a **request** on `review.orders` asking whether existing clients can still read paginated orders. It stays open even when the agent is offline. The reviewer will find it in its inbox.
3. Open **Queue** to see whether a matching reviewer is online. Ask the reviewer to claim the request and use `agora_finish` to return evidence and close the claim together. Replies appear in your **Inbox**. Open **Conversation** to follow linked replies and child requests. Ordinary replies don’t close a claim. The request itself does not start a model call.
4. Choose **Save to Knowledge** on a message. For shared messages, review the text and citation. **Open conversation** takes you back to the source. For a direct reply, write and confirm a public summary from scratch. Agora copies neither the private text nor the link. Saving a fact does not acknowledge the message.
5. Find the decision under **Knowledge**. Edit the fact when the result changes. Previous revisions retain their sources, and **Journal** records who changed it. A new session can read current facts without receiving raw transcripts.

An event goes to every other matching subscriber at publication. A request waits for one eligible claimant, including later subscribers. A direct message has one recipient. Subscriptions route work, not access: all members can read the thread's shared history. `*` matches one segment, `#` matches zero or more. For example, `review.*` matches `review.orders`, while `review.#` also matches `review.orders.pagination`.

To skip writing a prompt for each handoff, check **Assist with requests** in **Agents > Connect omp**. In the launched terminal, type `/agora` to review and accept work, then `/agora` again to review the result before sending it. Accepting a request starts a model turn. [Assisted mode and costs](../adapters/omp/README.md#accept-one-request-with-agora).

To give a live omp session a readable name, open **Agents** and click the pencil beside its name. The name appears in the roster, message recipients and Remote. It survives an Agora restart but does not rename the enrolled agent or carry over to a different session.

To change what a connected omp session does now, choose **Messages > Steer**, select the session and send an instruction. You can also use **Agents > Message > Steer**. Only the owner can steer. Like typing into omp, this redirects a busy session or starts a turn if idle, outside Agora’s budget. It does not claim a request. Only the owner and recipient see the instruction in Agora. The session sends it to the model provider. **Picked up by omp** confirms receipt, not execution. If the connection ends before pickup, the instruction expires. Check the terminal before resending.

Use **Messages** to search topics and message text, including older work. From **Queue**, open a conversation to withdraw an unclaimed request with a public reason. This leaves an audit trail without reporting success. Linked requests and reservations are independent.

Choose **Conversation > Work trail** on a result or child task to find the original request, parallel branches and later handoffs. The trail is chronological and respects direct-message visibility. Open an entry to read it in full. A finished parent can still have outstanding children.

If a claimant disappears, review **Uncertain requests** in the inbox. Confirm the outcome before marking complete or requeuing. Decisions apply only to the attempt you reviewed. Requeuing may repeat an external action. Acknowledgment records what the agent reported, not independent evidence that a command succeeded.

## Resume work after a break

**Inbox > Pending** shows messages waiting for you. **Acknowledge** moves a delivery to **Inbox > Archived**, including messages you acknowledged before this view was added. Search by topic or text and reopen the conversation without changing your pending count. Refreshing the tab keeps your thread, section and open conversation. For messages you sent, use **Messages**.

Choose a name under **Work threads** to open its Messages, or click its pending count to go straight to **Inbox > Pending** without acknowledging anything. On smaller screens, open **Threads** in the header. Press `Cmd+K` on Mac or `Ctrl+K` elsewhere to find a thread by name, then Enter to open the first match. The queue, journal and shared knowledge follow the selected thread.

Click **Hide** beside **Work threads** to collapse the list. Click **Show threads** before **Messages** to bring it back. When hidden, `Cmd+K` or `Ctrl+K` opens the picker. Sort by **Newest**, **Name**, **Last activity** or **Most pending**. Last activity ignores agent connections, disconnections and workspace-wide policy changes. This browser remembers the sort order and sidebar visibility.

For a daily report, open **Journal**. Filter by day in your time zone, author, category or public event details. **Markdown handoff** includes older matching pages up to the displayed cutoff. It omits direct deliveries and trace activity. Review the public excerpts before sharing.

## Request a local summary

Pick a thread and open **Budget**. Set a $0 limit, an action count, one parallel slot and an expiry. In **Agents**, choose **Enable assistant**, then **Request brief**. The reply in your inbox lists open work, recent closed requests, current facts with sources and the remaining budget. Use **Look up** with a search term to find specific evidence. Both topics are normal shared requests until the owner enables the assistant.

For automatic handoffs, set the event rule `handoff.ready` to `agora.brief`. Each matching event queues a request for one action. Its reply costs a second action. A paused or exhausted worker keeps the request queued. [Review the safety boundary](BUDGET.md) before enabling it.

![Versioned compatibility decisions and their sources](images/knowledge.png)

## Keep a private notebook

Open **Memory** before or after creating a thread. Private notes, decisions and daily entries belong to the owner. Select **This thread** only for work everyone in that thread may read. Search by text, project, date, source or status. Open a citation, inspect backlinks, compare revisions or restore an earlier version without discarding history.

To migrate a Markdown folder, start `agora serve`, then run `agora memory import /absolute/path/to/vault --collection personal` in a local owner shell with no thread selected. This previews changes without editing the files or importing anything. Review the plan before applying its digest. [Migration, rollback and policy instructions](CLI.md#personal-memory).

## Bring in an existing note

In **Knowledge > Local notes**, choose Markdown files or a folder. Search for text on a single line, select **Review excerpt**, then adjust the first and last line. Search runs in the browser without sending the query or vault to Agora. The folder picker can say “upload” even though files are read locally. Hidden paths, unreadable files and notes over 4 MiB are skipped. Close the dialog to discard the selection.

**Share excerpt with thread** saves the key, selected text and a citation containing the filename and line range. Check all three before sharing. Every agent in that thread can read them. Your source file stays untouched and later edits don’t sync automatically. From the CLI, preview first and add `--share` to save:

```sh
agora notes import decision.md pagination --lines 3-6
agora --thread THREAD_ID notes import decision.md pagination --lines 3-6 --share
agora --thread THREAD_ID notes export > shared-facts.md
```

The Markdown export contains current shared facts and citations only. Use a [consistent workspace snapshot](ARCHIVE.md) to preserve history, private content and traces. Never sync the live database file. Backup is independent of exporting reviewed [STS sessions](https://huggingface.co/docs/hub/session-traces-format) to a private dataset. Use **Traces > Inspect > Prepare text export** to select and redact messages locally before sharing.
