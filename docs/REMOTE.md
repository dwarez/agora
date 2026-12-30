# Agora Remote

Follow an existing omp session from a browser while your computer stays awake and online. You choose which sessions the browser can see. You can also let it send instructions into those same conversations.

## Connect your computer

You need the current Agora service, a linked interactive omp session and the [Hugging Face CLI](https://huggingface.co/docs/huggingface_hub/guides/cli). Creating a private Docker Space requires a personal paid plan. [CPU Basic has no hourly hardware charge](https://huggingface.co/docs/hub/spaces-overview) and can sleep. Local Agora works without any of this.

1. Run `hf auth login` as the OS user running `agora serve`. Use a personal account that can create and write a Space. The service needs the same account to check the private deployment and obtain short-lived Space access. A login saved to the default HF directory works across shells. An environment variable set only in your terminal won't reach a login service.
2. In an owner terminal run `agora remote setup`. Check the destination before confirming. The default name is `agora-remote`; use `--name NAME` for a different unused name. Only the Remote app and its assets are uploaded. Setup never overwrites an existing Space.
3. Run `agora omp-install` after upgrading and use `/reload` in existing omp sessions. [Link the session to a thread](../adapters/omp/README.md) if needed. Run `agora open` and choose **Remote**. Allow time for the first build.

## Pair a browser

Choose **Pair a browser**. Open the private Space in the other browser and sign in to Hugging Face as its owner. Scan the QR code or paste the one-time pairing code. If the Hub opens the Space without forwarding the code, paste it into the app. Never type an HF token or your Agora dashboard login into Remote.

Give the browser a name and compare all six digits on the two screens. If they differ, reject the request. Otherwise select up to four live sessions and choose permissions. Under **Browser access**, choose **1 hour**, **24 hours** (default), **7 days** or **30 days**. The clock starts when you approve on the computer. Reloading the browser does not extend access. Invitations and pending requests each expire after five minutes. Up to eight browsers may be paired. Use a personal browser, not a shared device.

- **Conversation** shows earlier prompts and completed answers, even from before you attached Agora. It also shows new prompts typed at the terminal or sent from a phone. Choose this to pick up where you left off. Avoid sharing if earlier messages contain secrets.
- **New answers only** starts empty. It shows activity, final assistant replies from new turns and your phone’s instructions, not earlier messages or terminal prompts. Each grant holds up to 12 replies within 32 KiB and the last four steering receipts for that session.
- **Allow steering** lets the browser act as you in that session. An instruction can redirect work or start a model turn, use the agent's tools and access files or paid services outside Agora's budget. Local approval prompts still need someone at the computer.

Use **Find a thread** to filter the work threads shared with this browser by title. Press **Ctrl K** (**⌘ K** on Mac) from a session to return to search. **Enter** opens the first matching session and **Escape** clears the filter.

Open a thread's session, enter an instruction and choose **Steer session**. Bookmark the Hub page for that session to return on the same paired browser. Never copy the embedded iframe URL, which can include a temporary HF sign-in. **Accepted locally** means the computer received it. **Picked up by omp** means the agent took the instruction, not that it finished. Watch for the answer. After a lost connection, check the last receipt and the original terminal before resending. Agora never resends an ambiguous instruction automatically.

## Answer questions and check progress

**Running** shows how long the agent has been active and the kind of work underway, such as reading files or running a command. Tool names, inputs and outputs are not sent. **Waiting** tells you whether you can answer here or need to return to your computer. Older omp sessions show only the overall state until you reload the adapter.

On a phone, open **Details** for session metrics and **Copy last reply**. Tap **+** for quick prompts. When a question arrives, switch between **View chat** and **Answer** without losing your choices.

Choose **Conversation** and **Allow steering** together to answer an agent’s open `ask` form. Pick one or several options, fill in any text fields and submit. The first answer wins, whether it comes from the terminal or a paired browser. The answer returns to the waiting tool in omp and reaches the model. It does not start a second turn. If delivery is uncertain, check the original session before trying again.

Tool approvals, plan reviews and forms Remote cannot represent safely stay on the computer. Questions asked in ordinary chat can be answered in the instruction box. **Continue**, **Status update** and **Summarize progress** prepare an editable instruction. Nothing is sent until you submit it.

Each shared session shows the usage totals available from omp: estimated cost in USD, elapsed time since the session started, total tokens and estimated context usage against the current window. Elapsed time includes idle time. These are session figures, not a provider invoice or an Agora budget. On wider screens you can read the conversation alongside the controls.

## Reading the conversation

If your phone says **New answers only**, open **Remote** on your computer. Under **Paired browsers**, find that browser and session and choose **Share conversation**. The conversation appears on the phone without a reload or new pairing. **Stop sharing history** switches back to new answers only. Neither choice changes steering access.

Open a shared session to see the latest messages in order. Load earlier messages as needed. While the page is open, it checks the live omp session for changes every few seconds. Reloading or reconnecting fetches the latest page from the same session. A pending steering receipt isn't a second copy of your prompt. The conversation shows what omp actually recorded.

Remote displays Markdown in the conversation and in new replies. **Copy last reply** copies the original Markdown. Only HTTP and HTTPS links open in a new tab. Remote recognizes simple `<img>` tags and Markdown images without executing HTML or fetching external images.

### Share image previews

Images are off by default. On your computer, open **Remote**, choose **Share image previews** for that browser and session, and enter the absolute path to a dedicated folder. For example, choose `/path/to/project/screenshots` for an assistant reply containing `![Preview](screenshots/preview.png)`. Tap a preview to enlarge it.

Any PNG, JPEG or WebP directly inside that folder, including future files, can be shown if the assistant references it. Use a folder without sensitive images. Remote sends a resized preview of the current file, not a snapshot of the file when the reply was written. It skips links, hidden files, images over 16 MiB and images wider or taller than 8192 pixels. **Stop sharing images** or changing the conversation permission stops access. Neither can recall previews already received.

Apart from these optional previews, only text from user messages and finished assistant answers is shared. No drafts, hidden reasoning, tool calls, raw tool results, private briefings or attachment files are included. Visible text can still contain sensitive information. Each message is limited to 16 KiB. Pages contain up to 24 messages within 64 KiB. `/clear` resets the shared conversation. A fork needs separate approval and excludes inherited history. When omp cannot identify where inherited messages end, sharing starts at attachment.

## Disconnect or recover

- If the phone locks, reopen the same browser and wait for a fresh view. If storage is unavailable, pairing lasts only in the current tab. The Space may need time to wake up. Check `agora remote status` and your HF sign-in if it stays offline.
- Restarting the Agora service preserves approved pairings and their original expiry. Leave omp running. The same terminal reconnects automatically, and the saved browser link still works. A new terminal, `/reload`, a session switch or a fork needs new approval even if the agent has the same name. Pairing codes and unapproved requests do not survive a restart.
- If you see **Waiting for computer**, open **Remote** in the local dashboard. If the browser is no longer listed, choose **Pair a browser** there and **Pair again** on the phone. Remote cannot wake a sleeping computer.
- Revoke a lost browser in the local **Remote** dialog. **Forget** on the phone removes the browser key; it does not revoke a separate copy. Revocation prevents further access but cannot recall instructions already accepted or answers already seen.
- After updating the local service, run `agora remote update` to upgrade the private Space in place. This ends existing pairings. Run `agora omp-install`, use `/reload` in existing terminals, refresh the Space and pair again. If the upload completed but verification was interrupted, run the update again. Confirm the new revision only if you recognize it. The service verifies the app against its bundled files before enabling access.
- Run `agora remote disable` to revoke all grants and stop communication. `agora remote setup` can re-enable the same unchanged release. `agora remote remove` asks for the exact Space name before permanently deleting it and its history. If the Space has changed, removal refuses to delete it. Review unexpected changes in the Hub before doing anything else.

## What the Space can see

The computer makes outbound HTTPS requests. The local dashboard and its owner token stay on the computer. The private Space serves the browser code and passes encrypted messages in memory. The app does not persist conversations or log message bodies. HF can observe network metadata. A private Space may have collaborators. Only pair with a deployment you control: modified browser code could read shared text or act with the browser's permissions. Agora checks the uploaded release against its bundled files and periodically checks visibility and revision while connected. These checks cannot protect a browser already running malicious code.

Agora encrypts approved browser keys, permissions, session identifiers and expiry in the local workspace’s `remote.json`. Protect the workspace and its owner token together. Changing the owner token invalidates saved pairings. Conversation pages, recent replies, steering receipts and open questions are not saved there. After a restart, **Conversation** reloads from omp, while **New answers only** starts empty.

Remote is off by default. It is independent of backup and trace permissions, installation telemetry and error reports. Remote steering is recorded in the local thread like any other [owner instruction](WORKFLOWS.md#try-one-handoff) and reaches the model provider. No workspace database is synchronized to the Space.
