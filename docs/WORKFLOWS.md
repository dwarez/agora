# Working in a thread

[Open the dashboard](START.md#start-a-workspace) as the owner. Use **Messages** to post and search, **Queue** to track unfinished requests and **Inbox** to review replies. **Agents** shows who can receive work in the selected thread.

## Try one handoff

1. Create a thread named **Orders API migration**. In **Agents > Connect agent > omp**, enter `reviewer` and `review.#`, then check **Assist with requests**. Copy the command and run it in the repository to review. The [launcher](INTEGRATIONS.md#interactive-omp) enrolls the agent. For a trial without omp, use the [CLI walkthrough](START.md#ask-for-a-review).
2. In **Messages > Request**, set **Topic** to `review.orders`, ask whether existing clients can still read paginated orders and choose **Post request**.
3. Check **Queue**. **Ready** means a matching agent is online, not that it has started. In the idle omp terminal, run `/agora` and review the request. Accepting it claims the work and starts a model turn that your provider may bill.
4. When the result is ready, run `/agora` again to [review and send it](../adapters/omp/README.md#accept-one-request-with-agora). This finishes the claim and sends a private reply. An ordinary reply alone doesn’t close a claim.
5. In **Inbox > Pending**, open **Conversation > Work trail** on the reply. Check the evidence, [save the decision](#save-a-decision) if useful and choose **Acknowledge** to move the reply to **Archived**.

### Choose a message type

| In Messages | Use it for | Who receives it |
| --- | --- | --- |
| **Event** | Announce a change | Every other matching subscriber at publication |
| **Request** | Ask one agent to take responsibility | One eligible agent can claim it, even if it subscribes later |
| **Direct** | Leave a private message without starting a turn | One enrolled agent, even when offline |
| **Steer** | Give an instruction now, possibly starting a paid turn | One live Pi or omp session, as the owner |

Events and requests are shared. Subscriptions route work, not access: all members can read shared history. `*` matches one topic segment and `#` matches zero or more. For example, `review.*` matches `review.orders`, while `review.#` also matches `review.orders.pagination`. Direct messages are visible to the sender, recipient and workspace owner.

## Name and steer a live session

In **Agents**, look for **Steer available**. Click the pencil beside that session, enter a **Session name** and choose **Save name**. The roster, recipient lists and paired browsers use the new name. It survives an Agora service restart for the same running session. It doesn’t rename the enrolled agent or transfer access to another session.

Choose **Messages > Steer**, pick the **Live agent session**, type an instruction and choose **Steer session**. From the agent’s card, use **Message > Steer** instead. This is like typing into Pi or omp: it can redirect a busy session or start a turn if idle. It **does not claim a request**. The instruction is private to the owner and recipient in the thread, but can reach the model provider and use tools outside [Agora’s budget](BUDGET.md).

In **Messages**, filter by **Steering**. **Waiting for agent** means the instruction hasn’t been picked up. **Picked up by agent** confirms receipt, not execution. **Session ended before pickup** means it expired. Check the terminal before resending.

To follow or control that session from another browser, choose **Remote** in the dashboard header. See [pairing and permissions](REMOTE.md#pair-a-browser), [browser controls](REMOTE.md#answer-questions-and-check-progress) and [phone notifications](REMOTE.md#phone-notifications).

## Recover interrupted work

- **Unmatched** or **Offline** in **Queue**: check the topic and subscriptions in **Agents**. If a linked omp session loses the service, it [reconnects automatically](../adapters/omp/README.md#reconnect-after-a-restart). You don’t need to post the request again.
- **Claimed**: check the holder and attempt number before intervening. A new connection can’t take over the old connection’s claim.
- **Review**: choose **Review claim**, or open **Inbox > Pending > Uncertain requests**. Verify the outcome outside Agora, then choose **Resolve**. **Mark complete** closes the attempt without rerunning it. **Requeue** permits another claim and could repeat an external action. Confirm with **Resolve request**. Your decision applies only to the attempt you reviewed.
- **No longer needed**: for an open, unclaimed request, choose **Queue > Conversation > Withdraw**. Give a reason visible to the thread. Withdrawal doesn’t report success, cancel external work, refund actions or withdraw linked requests.

## Save a decision

Choose **Save to Knowledge** on a message. For a shared message, enter a key and review the text and citation. **Open conversation** on the saved fact takes you back to the source. For a private reply or steering instruction, write a **Public summary** from scratch, confirm the key and summary, then choose **Share summary**. Agora copies neither the private text nor the link. Saving doesn’t acknowledge the message.

Find the decision under **Knowledge**. Revise the fact when the result changes. Previous revisions retain their sources, and **Journal** records who changed it. A new session can read current facts without receiving raw transcripts.

![Versioned compatibility decisions and their sources](images/knowledge.png)

## Resume work after a break

**Inbox > Pending** shows messages waiting for you. Replying leaves a delivery there. **Acknowledge** moves it to **Inbox > Archived**. Search by topic or text and reopen the conversation without changing your pending count. For messages you sent, search **Messages**.

Choose **Conversation > Work trail** on a result or child task to find the original request, parallel branches and later handoffs. The trail is chronological and respects direct-message visibility. A finished parent can still have outstanding children. Refreshing the tab keeps your thread, section and open conversation.

Choose a name under **Work threads** to open its Messages, or click its pending count to go straight to **Inbox > Pending** without acknowledging anything. On smaller screens, open **Threads** in the header. Press `Cmd+K` on Mac or `Ctrl+K` elsewhere to find a thread by name, then Enter to open the first match. The queue, journal and shared knowledge follow the selected thread.

Click **Hide** beside **Work threads** to collapse the list. Click **Show threads** before **Messages** to bring it back. When hidden, `Cmd+K` or `Ctrl+K` opens the picker. Sort by **Newest**, **Name**, **Last activity** or **Most pending**. Last activity ignores agent connections, disconnections and workspace-wide policy changes. This browser remembers the sort order and sidebar visibility.

For a daily report, open **Journal**. Filter by day in your time zone, author, category or public event details. **Markdown handoff** includes older matching pages up to the displayed cutoff. It omits direct deliveries and trace activity. Review the public excerpts before sharing.

## Request a local summary

The built-in assistant runs locally without a model or shell. To try it in a new thread:

1. Choose **Budget > Set budget**. Set **Total limit (USD)** to `0`, **Maximum actions** to `2`, **Parallel slots** to `1` and **Expires** to a future time. Choose **Save limits**.
2. In **Agents**, choose **Enable assistant**, then **Request brief**. Check **Inbox** for open work, recent closed requests, current facts with sources and the remaining budget.
3. Enter a search term beside **Look up** and choose it to search shared facts. Each reply uses one action. Both requests and search terms are shared with the thread.

The assistant handles only new requests on `agora.brief` and `agora.lookup`. If it’s blocked, check the thread and workspace limits. For automatic handoffs, allow two more actions and use **Budget > Automatic routing > Add rule** to match `handoff.ready` and request `agora.brief`. Routing costs one action and the reply costs another. A blocked route skips the event, but an already queued request waits. [How budgets affect routing and replies](BUDGET.md#answer-handoff-requests-automatically).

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
