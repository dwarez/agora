# Agora Remote

Follow an existing Pi or omp session from a browser while your computer stays awake and online. You choose which sessions the browser can see. You can also let it send instructions into those same conversations.

## Connect your computer

You need the current Agora service, a linked interactive Pi or omp session and the [Hugging Face CLI](https://huggingface.co/docs/huggingface_hub/guides/cli). Creating a private Docker Space requires a personal paid plan. [CPU Basic has no hourly hardware charge](https://huggingface.co/docs/hub/spaces-overview) and can sleep. Local Agora works without any of this.

1. Run `hf auth login` as the OS user running `agora serve`. Use a personal account that can create and write a Space. The service needs the same account to check the private deployment and obtain short-lived Space access. A login saved to the default HF directory works across shells. An environment variable set only in your terminal won't reach a login service.
2. In an owner terminal run `agora remote setup`. Check the destination before confirming. The default name is `agora-remote`; use `--name NAME` for a different unused name. Only the Remote app and its assets are uploaded. Setup never overwrites an existing Space.
3. Run `agora pi-install` or `agora omp-install` after upgrading and use `/reload` in existing sessions. [Link the session to a thread](INTEGRATIONS.md) if needed. Run `agora open` and choose **Remote**. Allow time for the first build.

## Pair a browser

Choose **Pair a browser**. Open the private Space in the other browser and sign in to Hugging Face as its owner. Scan the QR code or paste the one-time pairing code. If the Hub opens the Space without forwarding the code, paste it into the app. Never type an HF token or your Agora dashboard login into Remote.

Give the browser a name and compare all six digits on the two screens. If they differ, reject the request. Otherwise select up to four live sessions and choose permissions. Under **Browser access**, choose **1 hour**, **24 hours** (default), **7 days**, **30 days** or **Until revoked**. The clock starts when you approve on the computer. Reloading the browser does not extend access. Invitations and pending requests each expire after five minutes. Up to eight browsers may be paired.

Choose **Until revoked** only in a personal browser profile you trust. Anyone with access to that profile and the private Space can reconnect. To keep an existing browser paired, open **Remote → Paired browsers → Edit access**, review the selected sessions, choose **Until revoked** and save.

- **Conversation** shows earlier prompts and completed answers, even from before you attached Agora. It also shows new prompts typed at the terminal or sent from a phone. Choose this to pick up where you left off. Avoid sharing if earlier messages contain secrets.
- **New answers only** starts empty. It shows activity, final assistant replies from new turns and your phone’s instructions, not earlier messages or terminal prompts. Each grant holds up to 12 replies within 32 KiB and the last four steering receipts for that session.
- **Allow steering** lets the browser act as you in that session. An instruction can redirect work or start a model turn, use the agent's tools and access files or paid services outside Agora's budget. Local approval prompts still need someone at the computer.

Use **Find a thread** to filter the work threads shared with this browser by title. Press **Ctrl K** (**⌘ K** on Mac) from a session to return to search. **Enter** opens the first matching session and **Escape** clears the filter.

Open a thread's session, enter an instruction and choose **Steer session**. Bookmark the Hub page for that session to return on the same paired browser. Never copy the embedded iframe URL, which can include a temporary HF sign-in.

Your instruction appears immediately as **Sending…**. **Accepted locally** means the computer received it. **Picked up by agent** means the agent took the instruction, not that it finished. The pending message gives way to the recorded prompt when it reaches the conversation. After a lost connection, check the last receipt and the original terminal before resending. Agora never resends an ambiguous instruction automatically.

## Phone notifications

**Turn finished** and **Input needed** are optional for each paired browser. They cover all sessions shared with that browser, including view-only sessions. Tap an alert to open the corresponding session in your private Space. Use the same browser profile you paired. Approvals and plans still need your computer.

In your paired browser, open **Work threads → Notifications** and choose **Set up notifications and copy code**. If your browser blocks copying, use **Copy** beside the setup code or manually copy the selected text. Choose **Open Agora Alerts**.

The shared [Agora Alerts](https://hf-dwarez-agora-alerts.hf.space/) page handles browser permission outside the Hub frame. It needs no login or Space of your own. **Never paste a pairing code or HF token into Alerts.**

- **iPhone or iPad (16.4 or newer):** in Safari choose **Share → Add to Home Screen**. Open Alerts from the Home Screen, paste the setup code and tap **Enable notifications**. Allow notifications. Copy the private return code back to Remote and tap **Enable**.
- **Other browsers:** tap **Enable notifications** and allow the prompt. If the tabs cannot communicate, paste the setup code into Alerts and copy the return code back to Remote as above.

In Remote, choose **Test notification**. “Test queued” means your computer accepted the request. Look for an alert on the device to confirm delivery.

To stop, choose **Turn off** in Remote and disable the subscription in Agora Alerts. Do both before changing pairings. Revoking the browser or letting it expire also stops new sends. Forgetting a browser only deletes its local pairing key.

Your computer sends Web Push directly to Apple, Google or Mozilla. The provider can see network metadata and timing. The encrypted payload contains only the event type and a private Space link with an opaque session reference, not names, messages, questions or credentials. The Alerts site can read this payload but cannot open a conversation on its own. Your computer encrypts the subscription and signing key with the other pairing settings. Alerts expire after at most two minutes; delivery depends on connectivity, phone permissions and Focus settings. Keep Agora and the terminal session running.

## Answer questions and check progress

**Running** shows elapsed time and the kind of work underway. With **Conversation** access, the open session also shows the current step from omp or the active item in its task list. These short labels can contain project details. Raw commands, tool arguments and results are not shared. **Waiting** tells you whether you can answer here or need to return to your computer. Reload the adapter in existing omp sessions to see task labels.

Tap the sliders beside the message box to open **Settings** for session metrics and **Copy last reply**. When the message box is unavailable, look for **Settings** in the header. Switch between **View chat** and **Answer** without losing your choices.

With **Conversation** and **Allow steering**, choose **Settings → Rename** to change the session name on the dashboard and all paired browsers sharing this session. The work thread and access permissions stay the same.

Choose **Conversation** and **Allow steering** together to answer a question. Pi’s `agora_ask` accepts a single choice or text. In omp, `ask` supports forms with several fields. The first answer wins, whether it comes from the terminal or a paired browser. The answer returns to the waiting tool and reaches the model without starting a second turn. If delivery is uncertain, check the original session before trying again.

With both permissions, open **Settings** in an idle session. **Switch** lists authenticated models with your current provider first. Search by provider or model ID, select a model and confirm. This changes the session, not your default. Future turns can send existing context to the new provider. **Compact conversation** asks the agent to summarize earlier context, which may lose details and incur charges. Neither action sends a chat message. If the controls are missing, update the adapter with `agora pi-install` or `agora omp-install` and restart the agent.

Tool approvals, plan reviews and forms Remote cannot represent safely stay on the computer. Questions asked in ordinary chat can be answered in the instruction box. Nothing is sent until you submit it.

Each shared session shows the usage totals available from the agent: estimated cost in USD, elapsed time since the session started, total tokens and estimated context usage against the current window. Elapsed time includes idle time. These are session figures, not a provider invoice or an Agora budget. On wider screens you can read the conversation alongside the controls.

## Reading the conversation

If your phone says **New answers only**, open **Remote** on your computer. Under **Paired browsers**, find that browser and session and choose **Share conversation**. The conversation appears on the phone without a reload or new pairing. **Stop sharing history** switches back to new answers only. Neither choice changes steering access.

Open a shared session to see the latest six messages. **Load earlier messages** retrieves up to 24 more at a time. The page checks for updates more often while the agent is working or picking up a message. Reopening a session link fetches its latest messages and status together without saving a transcript on the phone.

Remote displays Markdown in the conversation and in new replies. **Copy last reply** copies the original Markdown. Images appear as text descriptions. Remote never reads image files or downloads images. Other HTML stays plain text and only HTTP and HTTPS links open in a new tab.

Only text from user messages and finished assistant answers is shared. No drafts, hidden reasoning, tool calls, raw tool results, private briefings or attachment files are included. Visible text can still contain sensitive information. Each message is limited to 16 KiB. Pages contain up to 24 messages within 64 KiB. `/clear` resets the shared conversation. A fork needs separate approval and excludes inherited history. When the adapter cannot identify where inherited messages end, sharing starts at attachment.

## Disconnect or recover

- If the phone locks, reopen the same browser and wait for a fresh view. If storage is unavailable, pairing lasts only in the current tab. The Space may need time to wake up. Check `agora remote status` and your HF sign-in if it stays offline.
- Reopen the private Space in the same browser profile after a device restart. Agora reconnects automatically to the same running sessions. Clearing site data, switching browser profiles or using private browsing can lose your browser key. Pairing codes and unapproved requests do not survive a service restart.
- `/reload` keeps access for the same automatically linked conversation in the same running Pi or omp process and work thread. When upgrading an older adapter for the first time, you may need **Edit access** once. If you restart the agent, switch sessions or fork, use **Edit access** on the computer to share the new session. No new pairing code is needed.
- If you see **Waiting for computer**, open **Remote** in the local dashboard. If the browser is no longer listed, choose **Pair a browser** there and **Pair again** on the phone. Remote cannot wake a sleeping computer.
- Revoke a lost browser in the local **Remote** dialog. **Forget** on the phone removes the browser key; it does not revoke a separate copy. Revocation prevents further access but cannot recall instructions already accepted or answers already seen.
- After updating the local service, run `agora remote update` to upgrade the private Space in place. Refresh the Space in the same browser. Approved pairings keep their permissions and expiry. If verification was interrupted, run the update again. Confirm the new revision only if you recognize it. The service verifies the app against its bundled files before resuming access.
- Run `agora remote disable` to revoke all grants and stop communication. `agora remote setup` can re-enable the same unchanged release. `agora remote remove` asks for the exact Space name before permanently deleting it and its history. If the Space has changed, removal refuses to delete it. Review unexpected changes in the Hub before doing anything else.

## What the Space can see

The computer makes outbound HTTPS requests. The local dashboard and its owner token stay on the computer. The private Space serves the browser code and passes encrypted messages in memory. The app does not persist conversations or log message bodies. HF can observe network metadata. A private Space may have collaborators. Only pair with a deployment you control: modified browser code could read shared text or act with the browser's permissions. Agora checks the uploaded release against its bundled files and periodically checks visibility and revision while connected. These checks cannot protect a browser already running malicious code.

Agora encrypts approved browser keys, permissions, session identifiers and expiry in the local workspace’s `remote.json`. Protect the workspace and its owner token together. Changing the owner token invalidates saved pairings. Conversation pages, recent replies, steering receipts and open questions are not saved there. After a restart, **Conversation** reloads from the agent, while **New answers only** starts empty.

Remote is off by default. It is independent of backup and trace permissions, installation telemetry and error reports. Remote steering is recorded in the local thread like any other [owner instruction](WORKFLOWS.md#try-one-handoff) and reaches the model provider. No workspace database is synchronized to the Space.
