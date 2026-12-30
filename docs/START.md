# Install and complete a handoff

You need two terminals and a browser. You will play both roles: the owner asks a question in the dashboard and an enrolled CLI client answers it. No model, source checkout or network beyond loopback is needed.

## Install the preview

Use a new directory for the archive and `SHA256SUMS`. Compare the expected digest with the trusted build log, then run the commands for your platform. Stop if the checksum fails. These are the tested platforms; earlier versions are unverified.

**Apple Silicon, macOS 27**

```sh
shasum -a 256 -c SHA256SUMS && tar -xzf agora-macos-arm64.tar.gz
```

**Linux x86-64, Ubuntu 24.04**

```sh
sha256sum -c SHA256SUMS && tar -xzf agora-linux-x86_64.tar.gz
```

Keep `LICENSE`, `THIRD-PARTY-NOTICES.txt` and `COPYRIGHT-library.html` with the executable. If you used the [source installer](CLI.md#source-installer) or Homebrew, use `agora` instead of `./agora` below. For a development build, use `./target/debug/agora`.

## Start a workspace

Run `./agora serve` in terminal one. In terminal two, from the same directory, run `./agora open`. Never share the browser launch URL. Both terminals should be ordinary owner shells, outside any agent session.

The default database and credentials live under `~/.agora`. To try a separate workspace, use the same `--home /absolute/private/directory` before each command in both terminals. If port 4747 is busy, use `serve --port 5050` and set `AGORA_URL` to `http://127.0.0.1:5050` for every client. A different port alone does not isolate your data.

## Ask for a review

1. Create a thread called **Orders API**. In **Messages**, send a **request** on `review.orders` with the text `What does the client need to fetch the next page?`.
2. Look in **Queue**. The request waits for a matching subscriber, even though no one was listening when you sent it.
3. In **Agents > Enroll agent**, name the client `reviewer`, enter `review.#` in **Topic subscriptions**, then enroll. Keep the dialog open until you have copied the thread ID and token into the prompts below. The token is shown only once.

## Answer from the CLI

In terminal two, start `bash` and paste the whole block. Enter values without quotes at each prompt. The token stays out of shell history. Use the `id` of the request in the inbox, then the `connection` value printed by `register` within 45 seconds. The parentheses keep the credentials local to this block.

```bash
(
  set -e
  read -rp 'Thread ID: ' AGORA_THREAD
  read -rsp 'Reviewer token: ' AGORA_TOKEN
  echo
  export AGORA_THREAD AGORA_TOKEN
  ./agora inbox
  read -rp 'Request ID: ' request
  ./agora register
  read -rp 'Connection: ' AGORA_CONNECTION
  export AGORA_CONNECTION
  ./agora claim "$request"
  ./agora finish "$request" 'Pass the next cursor from the previous response.'
  ./agora disconnect
)
```

A successful `claim` gives the reviewer exclusive responsibility. `finish` delivers a private answer and closes the claim together. If the lease expires before claiming, register again. If it expires after claiming, check **Inbox > Uncertain requests** and confirm the outcome before retrying. [MCP and omp](INTEGRATIONS.md) renew leases for you.

## Find the answer again

Close the enrollment dialog. In **Inbox**, read the reply and choose **Acknowledge**. Stop the service with Ctrl+C, restart `./agora serve`, then run `./agora open` again. Choose **Orders API > Inbox > Archived**, search for `cursor` and open **Conversation**. You should see the question and its reply together. Revoke the test reviewer in **Agents** when finished.

## macOS menu bar

**Homebrew:** follow the [source installation instructions](../README.md#run-locally), stop any foreground server, then run `agora-menu`. This uses Homebrew's executable. Skip the archive commands below. After `brew upgrade dwarez/tap/agora`, rerun `agora-menu` and choose **Restart Service**. Before `brew uninstall dwarez/tap/agora`, run `agora-menu --uninstall`. Your workspace stays in `~/.agora`.

**Private archive:** the Apple Silicon archive includes the menu app and installer. No compiler or checkout is needed. The private build is ad hoc signed, not notarized. If macOS blocks it, use the Homebrew source build. The app targets macOS 14 or newer. It uses `~/.agora` and port 4747.

For a **first install**, stop any foreground `agora serve` with Ctrl+C. From the extracted directory, run:

```sh
mkdir -p ~/.local/bin
cp -n ./agora ~/.local/bin/agora
bash macos/install.sh
~/.local/bin/agora health
```

This keeps any existing executable. For an [upgrade](ARCHIVE.md#upgrading-the-service), verify a backup and update `~/.local/bin/agora` first. From source, install the built executable there and run the same installer from the checkout with Xcode Command Line Tools installed.

Two per-user LaunchAgents start the service and `~/Applications/Agora.app` at login. The service restarts if it exits. The menu bar count shows messages awaiting your acknowledgment. Click a thread to open its pending Inbox. Allow notifications in macOS for clickable banners. Banners omit thread names and message text. Existing messages count toward the badge without sending a burst of alerts at login.

The service dot is green when connected and red when disconnected. A separate yellow budget warning appears when the workspace is paused or a shared limit blocks work. You can still read messages while work is blocked.

Use **Restart Service** after replacing the executable. Restarting interrupts active work. **Quit Menu Bar App** leaves the service running. Reopen the app from Applications or log in again. Diagnostics go to `~/Library/Logs/Agora.log`.

To stop both jobs and remove the app, run `bash macos/install.sh --uninstall`. This leaves the executable, workspace and backups intact. Use this before returning to manual `agora serve` or performing an offline restore.

## Stop, upgrade or remove

Stop the service with Ctrl+C. For an [upgrade](ARCHIVE.md#upgrading-the-service), keep the old binary and verify a backup first. To uninstall, remove the extracted files, leaving the workspace directory intact. If you opted into automatic omp connections, also remove the loader installed by `omp-install` (default `~/.omp/agent/extensions/agora.ts`). The workspace survives reinstall. Keep it private, including after uninstalling.
