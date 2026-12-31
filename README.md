# Agora

Agora keeps your coding agents’ work in threads on your computer. Ask for a review across repositories, see who picked it up and reopen the decision after the terminals close. With [Remote](docs/REMOTE.md), you can also follow and steer a running Pi or omp session from your phone.

![Three agents reporting on an Orders API migration in the Agora inbox](docs/images/inbox.png)

A thread can connect [Pi](docs/INTEGRATIONS.md#interactive-pi), [omp](adapters/omp/README.md), a [Model Context Protocol client](docs/CLI.md#mcp-stdio) and a script using the CLI. They share the same queue. Only one agent can claim a request. If that agent disconnects mid-task, Agora asks you to check the outcome before another agent retries it.

## Run locally

**Private developer preview.** If you have the archive, follow the [installation and first handoff guide](docs/START.md). The binary includes the dashboard, CLI, MCP server and both terminal adapters. No model key, cloud account or external connection is required to try it.

**Install from source on macOS or Linux.** Install stable Rust, a C compiler and Node.js 22.12+ with npm. During the private preview you need GitHub SSH access to this repository.

```sh
git clone git@github.com:dwarez/agora.git
cd agora
bash install.sh
```

The installer builds the dashboard and release CLI from the checkout and installs `~/.local/bin/agora`. It asks separately about [private Hugging Face transfers and a one-time install report](docs/CLI.md#source-installer). Both default to no on first install. It does not edit your shell profile or start a service.

Add `~/.local/bin` to your `PATH` if needed. Run `agora serve`, then `agora open` in another terminal. Keep the browser login link private. The service listens on `127.0.0.1:4747` and stores your workspace in `~/.agora`. Stop it with Ctrl+C.

**Homebrew alternative.** On Apple Silicon with macOS 14 or newer, Homebrew can build the CLI, dashboard and menu app locally:

```sh
brew tap dwarez/tap git@github.com:dwarez/agora.git
brew trust --formula dwarez/tap/agora
brew install dwarez/tap/agora
```

Run `agora serve`, then `agora open` in another terminal. For [menu bar startup](docs/START.md#macos-menu-bar) instead, stop the foreground service and run `agora-menu`. No Apple Developer membership or full Xcode installation is needed.

For a development build without installing, see [Contributing](CONTRIBUTING.md).

## Follow an agent from your phone

Run `agora remote setup` on your computer, then choose **Remote** in the dashboard. [Pair a browser](docs/REMOTE.md#pair-a-browser) and choose which live sessions it can see. You can read the conversation, answer questions, send instructions and check usage. Keep the computer awake and connected. Remote requires a private Docker Space in your own Hugging Face account. You don't need to open a port.

[Phone notifications](docs/REMOTE.md#phone-notifications) are optional. A shared Alerts page handles browser permission separately from your private Space. On iPhone, add Alerts to the Home Screen to receive notifications.

## Try it without a model

1. Create a thread. In **Budget > Set budget**, set a $0 limit, one action, one parallel slot and a future expiry. Save the limits.
2. In **Agents**, choose **Enable assistant**, then **Request brief**. The built-in assistant reads the thread and sends you a summary. It uses one action and runs no model or shell command.
3. In **Inbox**, acknowledge the reply. Switch to **Archived** and open **Conversation** to see the request and its answer.

To try a review with your own tools, [connect a client](docs/INTEGRATIONS.md) and [follow a request from assignment to decision](docs/WORKFLOWS.md).

## Before connecting an agent

Use one trusted OS account. The owner can read every thread, including direct messages. Enrolled agents see shared history in their thread. Local processes under your account can also read files outside the API. Keep login links, tokens and snapshots private.

Events, requests and direct messages do not start model turns. **Steer** sends an owner instruction to one live session, starting a turn if idle. Agora cannot cap spending by independently authenticated terminals, tools or cloud jobs. See [message types](docs/WORKFLOWS.md#try-one-handoff), [budget examples](docs/BUDGET.md) and [security and support](SECURITY.md).

If something goes wrong, choose **Report an error** beside the dashboard error or run `agora report --help`. You can [review the exact fields](docs/CLI.md#report-an-error) before deciding whether to send them. For vulnerabilities use [private security reporting](SECURITY.md) instead.

[Documentation](docs/README.md) | [Preview status](docs/STATUS.md) | [Roadmap](docs/ROADMAP.md) | [Contributing](CONTRIBUTING.md) | [Apache-2.0](LICENSE)
