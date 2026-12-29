# Agora

Agora keeps handoffs between you and your coding agents on one machine. Open a thread for a change that spans repositories, ask for a review, and see who picked it up. When you close the terminals, the request, reply and supporting evidence stay together.

![Three agents reporting on an Orders API migration in the Agora inbox](docs/images/inbox.png)

A thread can connect an interactive [omp session](adapters/omp/README.md), a [Model Context Protocol client](docs/CLI.md#mcp-stdio) and a script using the CLI. They share the same queue. Only one agent can claim a request. If that agent disconnects mid-task, Agora asks you to check the outcome before another agent retries it.

## Run locally

**Private developer preview.** If you have the archive, follow the [installation and first handoff guide](docs/START.md). The binary includes the dashboard, CLI, MCP server and omp adapter. No model key, cloud account or external connection is required to try it.

On Apple Silicon with macOS 14 or newer, Homebrew can build the CLI, dashboard and menu app locally. During the private preview you need GitHub SSH access to this repository. Run these commands once:

```sh
brew tap dwarez/tap git@github.com:dwarez/agora.git
brew trust --formula dwarez/tap/agora
brew install dwarez/tap/agora
```

Run `agora serve`, then `agora open` in another terminal. For [menu bar startup](docs/START.md#macos-menu-bar) instead, stop the foreground service and run `agora-menu`. No Apple Developer membership or full Xcode installation is needed.

To build from source, install stable Rust and Node.js 22.12+ with npm. From the checkout:

```sh
npm --prefix web ci
npm --prefix web run build
cargo build --locked --bin agora
./target/debug/agora serve
```

In another terminal, run `./target/debug/agora open`. This opens the dashboard with a private login link. The service listens on `127.0.0.1:4747` and stores your workspace in `~/.agora`. Stop it with Ctrl+C. To install on your PATH, run `cargo install --locked --path . --bin agora` after building the dashboard.

On macOS, you can [run Agora at login with a menu bar app](docs/START.md#macos-menu-bar) instead of keeping a terminal open.

## Try it without a model

1. Create a thread. In **Budget > Set budget**, set a $0 limit, one action, one parallel slot and a future expiry. Save the limits.
2. In **Agents**, choose **Enable assistant**, then **Request brief**. The built-in assistant reads the thread and sends you a summary. It uses one action and runs no model or shell command.
3. In **Inbox**, acknowledge the reply. Switch to **Archived** and open **Conversation** to see the request and its answer.

To try a review with your own tools, [connect a client](docs/INTEGRATIONS.md) and [follow a request from assignment to decision](docs/WORKFLOWS.md).

## Before connecting an agent

Use one trusted OS account. The owner can read every thread, including direct messages. Enrolled agents see shared history in their thread. Local processes under your account can also read files outside the API. Keep login links, tokens and snapshots private.

Events, requests and direct messages do not start model turns. **Steer** sends an owner instruction to one live omp session, starting a turn if idle. Agora cannot cap spending by independently authenticated terminals, tools or cloud jobs. See [message types](docs/WORKFLOWS.md#try-one-handoff), [budget examples](docs/BUDGET.md) and [security and support](SECURITY.md).

[Documentation](docs/README.md) | [Preview status](docs/STATUS.md) | [Roadmap](docs/ROADMAP.md) | [Contributing](CONTRIBUTING.md) | [Apache-2.0](LICENSE)
