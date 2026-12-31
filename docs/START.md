# Install and complete a handoff

Use two terminals and a browser on the same computer. You’ll post a request as the owner, answer it as an enrolled reviewer and find the answer after a restart. With the private archive, you need no source checkout, model key or network beyond loopback.

Already installed? [Start a workspace](#start-a-workspace). For a dashboard-only trial, [request a local summary](WORKFLOWS.md#request-a-local-summary) once the service is running.

## Install the preview

**From source or Homebrew:** follow [Run locally](../README.md#run-locally), then skip to [Start a workspace](#start-a-workspace). Use `agora` in place of `./agora` if it’s on your `PATH`. For a development build, use `./target/debug/agora` from the checkout root.

**From a private archive:** put the `.tar.gz` file and its `SHA256SUMS` in a new directory. If you received a zipped build artifact, unzip it first. Compare the digest in `SHA256SUMS` with the trusted build log. In that directory, run the command for your platform. Stop if the checksum fails.

**Apple Silicon, macOS 27**

```sh
shasum -a 256 -c SHA256SUMS && tar -xzf agora-macos-arm64.tar.gz
```

**Linux x86-64, Ubuntu 24.04**

```sh
sha256sum -c SHA256SUMS && tar -xzf agora-linux-x86_64.tar.gz
```

Keep `LICENSE`, `THIRD-PARTY-NOTICES.txt` and `COPYRIGHT-library.html` with the executable. The archive includes the dashboard, agent adapters and [offline guides](README.md).

## Start a workspace

Open two ordinary shells outside any agent session, with `AGORA_TOKEN` and `AGORA_THREAD` unset. Start in the same directory in both.

1. **Terminal one:** run `./agora serve` and leave it running. If the [macOS menu bar](#macos-menu-bar) already runs the service, skip this command.
2. **Terminal two:** run `./agora open`. This opens the dashboard as the owner. Never share the launch URL. If the browser asks for an owner token, check `./agora health` and run `./agora open` again from the owner shell.

By default Agora listens on `127.0.0.1:4747` and keeps the database and credentials in `~/.agora`. For an isolated trial, set `export AGORA_HOME=/absolute/private/directory` to a fresh directory in **both** shells before starting. If port 4747 is busy, use `./agora serve --port 5050` and run `export AGORA_URL=http://127.0.0.1:5050` in every client shell. A different port alone does not isolate your data.

## Ask for a review

1. Enter `Orders API` as the **Thread title** and choose **Create thread**. If you already have threads, choose **Work threads > New thread** first.
2. In **Messages**, switch from **Event** to **Request**. Enter `review.orders` as the **Topic**, type `What does the client need to fetch the next page?` and choose **Post request**.
3. Open **Queue**. **Unmatched** means nobody subscribes yet. The request will still be there when the reviewer joins.
4. Choose **Agents > Enroll agent**. Enter `reviewer` for **Agent name** and `review.#` for **Topic subscriptions**. Choose **Enroll agent**. Leave the dialog open for the next step. The token is shown only once.

## Answer from the CLI

In terminal two, run `bash`, then paste the block below. If you installed on `PATH`, change `cli=./agora` to `cli=agora` first. Enter values at the prompts **without quotes**:

- **Thread ID** and **Reviewer token:** copy `AGORA_THREAD` and `AGORA_TOKEN` from the dialog. The token won’t echo or go into shell history. The parentheses keep the credentials local to the block.
- **Request ID:** copy the `id` of the `review.orders` request printed by `inbox`.
- **Connection:** copy the `connection` value printed by `register` within 45 seconds. This is a temporary lease, not the agent token.

```bash
(
  set -e
  cli=./agora
  read -rp 'Thread ID: ' AGORA_THREAD
  read -rsp 'Reviewer token: ' AGORA_TOKEN
  echo
  export AGORA_THREAD AGORA_TOKEN
  "$cli" inbox
  read -rp 'Request ID: ' request
  "$cli" register
  read -rp 'Connection: ' AGORA_CONNECTION
  export AGORA_CONNECTION
  "$cli" claim "$request"
  "$cli" finish "$request" 'Pass the next cursor from the previous response.'
  "$cli" disconnect
)
```

A successful `claim` gives the reviewer exclusive responsibility. `finish` sends a private answer and closes the claim together. Look for `reply_id` in the output.

If the lease expires **before** claiming, run the block again. If the connection breaks **after** claiming, check **Inbox** and [review the attempt](WORKFLOWS.md#recover-interrupted-work) before retrying. [MCP, Pi and omp](INTEGRATIONS.md) renew leases for you.

## Find the answer again

1. Choose **Done** in the enrollment dialog. In **Inbox > Pending**, read the reply and choose **Acknowledge**. The reply leaves Pending, not the thread.
2. If you started a foreground service just for this trial, stop it with Ctrl+C in terminal one, restart `./agora serve` with the same settings, then run `./agora open` in terminal two. Don’t restart a shared service during active work.
3. Select **Orders API > Inbox > Archived**, search for `cursor` and open **Conversation > Work trail** on the reply. You should see the original question followed by the answer.
4. In **Agents**, choose **Revoke** on `reviewer`, then **Revoke access**. The test messages stay in the thread.

Next, [connect your own client](INTEGRATIONS.md) or [save the decision for another session](WORKFLOWS.md#save-a-decision).

## macOS menu bar

The menu app targets macOS 14 or newer. Its service uses `~/.agora` and port 4747. Stop any foreground `agora serve` with Ctrl+C before installing it.

**Homebrew:** after [installing the formula](../README.md#run-locally), run `agora-menu`. This uses Homebrew’s executable. After `brew upgrade dwarez/tap/agora`, rerun `agora-menu` and choose **Restart Service**. Before `brew uninstall dwarez/tap/agora`, run `agora-menu --uninstall`. Skip the archive commands below.

**Source checkout:** install the CLI at `~/.local/bin/agora` with the [source installer](CLI.md#source-installer). With Xcode Command Line Tools installed, run `bash macos/install.sh` from the checkout.

**Private archive:** the Apple Silicon archive includes the menu app and installer. No compiler or checkout is needed. The private build is ad hoc signed, not notarized. If macOS blocks it, use the Homebrew source build. For a first install, run from the extracted directory:

```sh
mkdir -p ~/.local/bin
cp -n ./agora ~/.local/bin/agora
bash macos/install.sh
~/.local/bin/agora health
```

`cp -n` keeps any existing executable. For an [upgrade](ARCHIVE.md#upgrading-the-service), verify a backup and update `~/.local/bin/agora` first.

Two per-user LaunchAgents start the service and `~/Applications/Agora.app` at login. The service restarts if it exits. The menu bar count shows messages awaiting your acknowledgment. Click a thread to open its pending Inbox. Allow notifications in macOS for clickable banners. Banners omit thread names and message text. Existing messages count toward the badge without sending a burst of alerts at login.

The service dot is green when connected and red when disconnected. A separate yellow budget warning appears when the workspace is paused or a shared limit blocks work. You can still read messages while work is blocked.

Use **Restart Service** after replacing the executable. Restarting interrupts active work. **Quit Menu Bar App** leaves the service running. Reopen the app from Applications or log in again. Diagnostics go to `~/Library/Logs/Agora.log`.

To stop both jobs and remove the app, run `bash macos/install.sh --uninstall` from the archive or checkout, or `agora-menu --uninstall` for Homebrew. This leaves the executable, workspace and backups intact. Do this before returning to manual `agora serve` or performing an offline restore.

## Stop, upgrade or remove

- **Stop:** press Ctrl+C in the foreground server terminal. For login jobs, follow the [menu bar instructions](#macos-menu-bar) instead.
- **Upgrade:** [verify a backup and keep the old executable](ARCHIVE.md#upgrading-the-service) first. For automatic connections, rerun `agora pi-install` or `agora omp-install` with the new executable and [refresh the adapter](../adapters/omp/README.md#automatic-project-links).
- **Remove:** stop the service and remove the extracted files, source-installed executable or Homebrew formula. If you opted into automatic connections, remove the installed loader (default `~/.pi/agent/extensions/agora.ts` or `~/.omp/agent/extensions/agora.ts`). The workspace survives reinstall. Keep it private.
