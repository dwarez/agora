# Agora Remote

Follow an existing omp session from a browser while your computer stays awake and online. You choose which sessions the browser can see. You can also let it send instructions into those same conversations.

## Connect your computer

You need the current Agora service, a linked interactive omp session and the [Hugging Face CLI](https://huggingface.co/docs/huggingface_hub/guides/cli). Creating a private Docker Space requires a personal paid plan. [CPU Basic has no hourly hardware charge](https://huggingface.co/docs/hub/spaces-overview) and can sleep. Local Agora works without any of this.

1. Run `hf auth login` as the OS user running `agora serve`. Use a personal account that can create and write a Space. The service needs the same account to check the private deployment and obtain short-lived Space access. A login saved to the default HF directory works across shells. An environment variable set only in your terminal won't reach a login service.
2. In an owner terminal run `agora remote setup`. Check the destination before confirming. The default name is `agora-remote`; use `--name NAME` for a different unused name. Only the Remote app and its assets are uploaded. Setup never overwrites an existing Space.
3. Run `agora omp-install` after upgrading and use `/reload` in existing omp sessions. [Link the session to a thread](../adapters/omp/README.md) if needed. Run `agora open` and choose **Remote**. Allow time for the first build.

## Pair a browser

Choose **Pair a browser**. Open the private Space in the other browser and sign in to Hugging Face as its owner. Scan the QR code or paste the one-time pairing code. If the Hub opens the Space without forwarding the code, paste it into the app. Never type an HF token or your Agora dashboard login into Remote.

Give the browser a name and compare all six digits on the two screens. If they differ, reject the request. Otherwise select up to four live sessions, choose permissions and approve locally. Invitations and pending requests each expire after five minutes. Up to eight browsers may be paired. Use a personal browser, not a shared device.

- **View only** shows activity and final assistant replies from new turns. Earlier turns, hidden reasoning, tool output and conversation history are not mirrored. Visible replies can still contain private information. Answers are clipped to 16 KiB, and the most recent 12 replies within 32 KiB and four instructions per session are kept in the current browser grant.
- **Allow steering** lets the browser act as you in that session. An instruction can redirect work or start a model turn, use the agent's tools and access files or paid services outside Agora's budget. Local approval prompts still need someone at the computer.

Open a thread's session, enter an instruction and choose **Steer session**. Bookmark the Hub page for that session to return on the same paired browser. Never copy the embedded iframe URL, which can include a temporary HF sign-in. **Accepted locally** means the computer received it. **Picked up by omp** means the agent took the instruction, not that it finished. Watch for the answer. After a lost connection, check the last receipt and the original terminal before resending. Agora never resends an ambiguous instruction automatically.

## Disconnect or recover

- If the phone locks, reopen the same browser and wait for a fresh view. If storage is unavailable, pairing lasts only in the current tab. The Space may need time to wake up. Check `agora remote status` and your HF sign-in if it stays offline.
- Access expires after 24 hours or a service restart. A terminal disconnect, session switch or fork does not transfer permissions to a new connection. Pair again to change sessions. Remote cannot wake a sleeping computer.
- Revoke a lost browser in the local **Remote** dialog. **Forget** on the phone removes the browser key; it does not revoke a separate copy. Revocation prevents further access but cannot recall instructions already accepted or answers already seen.
- Run `agora remote disable` to revoke all grants and stop communication. `agora remote setup` can re-enable the same unchanged release. `agora remote remove` asks for the exact Space name before permanently deleting it and its history. If the Space has changed, removal refuses to delete it. Review unexpected changes in the Hub before doing anything else.

## What the Space can see

The computer makes outbound HTTPS requests. The local dashboard and its owner token stay on the computer. The private Space serves the browser code and passes encrypted messages in memory. The app does not persist conversations or log message bodies. HF can observe network metadata. A private Space may have collaborators. Only pair with a deployment you control: modified browser code could read shared text or act with the browser's permissions. Agora checks the uploaded release against its bundled files and periodically checks visibility and revision while connected. These checks cannot protect a browser already running malicious code.

Remote is off by default. It is independent of backup and trace permissions, installation telemetry and error reports. Remote steering is recorded in the local thread like any other [owner instruction](WORKFLOWS.md#try-one-handoff) and reaches the model provider. No workspace database is synchronized to the Space.
