# Building and checking Agora

Use a current stable Rust toolchain, Node.js 22.12+ and npm. Bun runs the native adapter's pure policy tests. Optional archive checks need `age` and `age-keygen`.

```sh
npm --prefix web ci
npm --prefix web run build
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
bun test ./adapters/omp/*.test.ts ./web/*.test.ts
node scripts/check-docs.mjs
cargo test --lib archive::tests::age_roundtrip -- --ignored
```

Rebuild `web/dist` after browser changes, then rebuild the binary. Exercise the embedded UI against a new `AGORA_HOME` rather than your own workspace. No production service or Hub credentials are required for local tests.

`bash tests/installer.sh` builds the dashboard and release CLI in the checkout, installs into a disposable home and checks consent, overwrite protection, telemetry fields and the private transfer gate. It disables telemetry and runs archive commands without the HF CLI.

`cargo test --locked --lib server::remote` runs an isolated local Space and workspace. For browser coverage, run the following after building the dashboard. Use an absolute path for Chromium. These checks use no HF login, model or external push service.

```sh
AGORA_TEST_CHROME=/path/to/chromium cargo test --locked --lib server::remote
web/node_modules/.bin/playwright-core install webkit
AGORA_TEST_WEBKIT=1 cargo test --locked --lib server::remote
node web/alerts.e2e.mjs /path/to/chromium
```

The Remote checks cover pairing, reconnect, revocation, steering, questions, model controls and encrypted notification requests. The Alerts check drives the service worker in Chromium, including rejected notification links. WebKit emulation does not prove installation or delivery on a physical iPhone. Keep the QR generator's MIT notice alongside qrcode.react's ISC notice.

When adding a guide, link it from [the documentation index](docs/README.md) and add it and its assets to the reviewed list in `scripts/check-docs.mjs`. The check resolves local links, headings and images without contacting external sites. It runs on both the source and unpacked previews.

`node tests/reports.mjs ./target/debug/agora` tests report consent, the owner boundary and the write-only HTTP receiver locally. `reports/` contains the separate Space build context. It requires a dedicated private Bucket mounted at `/reports` and no account token. The receiver checks codes, messages, source files and frames against `reports/codes.json` and accepts a bounded user description. It limits writes globally without keeping per-user identifiers. Treat reports as unverified, not authenticated user counts.

After `cargo build --locked`, `node tests/standalone.mjs ./target/debug/agora` uses the binary in a fresh working directory with an empty PATH. It enrolls an MCP reviewer, claims a request, delivers a private result and checks that the owner can still read it after a restart.

For the end-to-end handoff check, run `cargo build --locked` followed by `node tests/endurance.mjs ./target/debug/agora`. The default runs three rounds including a forced restart. Append a duration in minutes (for example `120`) to exercise the service over time. The driver creates and removes its own workspace, starts only loopback services and uses simulated ledger entries. It never uses an installed workspace or paid providers.

Test the dashboard with `node web/dashboard.e2e.mjs ./target/debug/agora /path/to/chromium`. Use a standalone Chromium test binary, or omit the last argument if the matching Playwright browser is already installed. This opens a temporary headless profile and disposable service. CI uses the Linux runner's Chrome and checks desktop and mobile layouts without any account credentials.

Run `node tests/memory.mjs ./target/debug/agora` for the two-project import and disconnected-vault rehearsal, and `node web/memory.e2e.mjs ./target/debug/agora /path/to/chromium` for note editing and recovery. `cargo test --lib memory::search -- --nocapture` reports synthetic evidence retrieval and abstentions. These fixtures do not replace a paired trial with real tasks.

Run `node tests/field.mjs ./target/debug/agora` for [private handoff measurement](docs/CLI.md#record-paired-field-work), missing sessions, interrupted work, unpriced costs and snapshot recovery. All session fixtures and Git roots are disposable. Do not register test cases in an operator's ledger.

For the optional [offline reader](docs/CLI.md#ask-a-question-locally), run `node tests/evidence.mjs ./target/release/agora ~/.local/share/agora-reader /path/to/manifest.json`. The manifest contains `docs` (path, body, optional previous text), `foreign` (unrelated documents) and `cases` (query, expected path and a unique answer substring, both null if missing). The driver creates separate private and thread copies, checks every returned ID, revision and quote, and reports hits, misses, abstentions, reader input tokens and end-to-end latency. Freeze the manifest before evaluation. Never use private notes or rerun a development set as held-out evidence.

`node tests/recovery.mjs PATH_TO_SCHEMA_8_BINARY ./target/release/agora DIRECTORY_WITH_AGE_AND_AGE_KEYGEN` exercises an interrupted encrypted backup, migration, restore and rollback in disposable workspaces.

## Private previews

Every branch push and pull request runs the Linux checks, an encrypted schema 8 upgrade and rollback, client and documentation checks, and native Apple Silicon menu and Homebrew installs. Homebrew always builds the candidate revision. It also builds the pinned revision on formula changes, new branches, pull requests, scheduled and manual runs. Security checks cover workflow and shell syntax, secrets in history, Rust vulnerabilities and high or critical npm advisories. The `ready` job fails if any prerequisite fails or is skipped. Use it as the required feature check when enabling branch protection.

On private `main`, every push and the weekly run rehearse packaging after `ready` passes. Ubuntu 24.04 x86-64 and macOS 15 arm64 runners build in parallel. Each verifies the source revision, checksum and notices, tests its extracted executable and compares the archive byte for byte with a second build. Require both platforms to pass before release.

To retain private artifacts for one day, go to **Actions > Check > Run workflow**, select `main` and enable the preview checkbox. Automatic runs never upload a build. No tag, release or deployment is created.

For a local preview on Apple Silicon or Linux x86-64, run `npm --prefix web ci`, then `cargo fetch --locked`, then `node scripts/preview.mjs EMPTY_DIRECTORY`. This rebuilds the dashboard and the native release with remapped source paths under `target/preview` and packages the binary, build information, offline guides, Apache license, dependency notices and a separate checksum file. Keep the notices with the binary. The generated list is an aid to review, not clearance for distribution.

Download and unzip the artifact from that run on a compatible Linux system. Check the digest against the build log, then run in a fresh directory:

```sh
sha256sum -c SHA256SUMS
tar -xzf agora-linux-x86_64.tar.gz
./agora serve
```

Use `./agora open` in a second terminal. The dashboard and terminal adapters are embedded. The external `pi`, `omp`, `age` and `hf` programs are needed only for their respective integrations.

Run `node web/install.e2e.mjs PREVIEW_DIRECTORY /path/to/chromium` with the directory containing the archive for your platform. It uses disposable homes, an empty CLI `PATH` and a temporary browser profile to exercise the first handoff, reinstall and recovery. The macOS login job trial runs only on a fresh GitHub-hosted runner. Neither check simulates a quarantined browser download or an independent human.

### Review a candidate

The Apple Silicon build also requires Xcode Command Line Tools. After extraction, run `codesign --verify --strict macos/Agora.app`. Test the login installer only in a disposable macOS account. Confirm that uninstall leaves the workspace intact.

Build from a clean checkout of the exact candidate revision. Use the same host OS, SDK, compiler, Node.js and npm versions for both builds, the checked-in lockfiles and no custom compiler flags. Keep the output directories outside the checkout. Compare `BUILD.txt` with the intended revision and toolchain. A modified checkout is for development only.

```sh
npm --prefix web ci
cargo fetch --locked
first=$(mktemp -d)
second=$(mktemp -d)
node scripts/preview.mjs "$first"
node scripts/preview.mjs "$second"
cmp "$first/SHA256SUMS" "$second/SHA256SUMS"
```

This checks repeatability on one toolchain, not identical output across different operating systems or compilers. Test the extracted executable with `tests/standalone.mjs`, `tests/endurance.mjs` and the dashboard checks above. Rehearse a [fresh restore](docs/ARCHIVE.md#local-only) and the [first handoff](docs/START.md) without the source tree. Have an independent tester record the platform, revision, elapsed time, slowest step, corrections and whether they could find the archived reply without help. Do not collect transcripts or credentials.

### Redistribution

Agora source, the temple icon and the example screenshots ship under [Apache-2.0](LICENSE). Keep `LICENSE`, `THIRD-PARTY-NOTICES.txt` and `COPYRIGHT-library.html` with each distribution. The project license does not replace third-party terms. For source redistribution retain the font license and existing notices, identify modified files and preserve applicable attributions.

- The bundled [Departure Mono 1.500](https://github.com/rektdeckard/departure-mono/releases/tag/v1.500) web font differs from the upstream file. Keep the font under the SIL Open Font License with its copyright, reproduced in `THIRD-PARTY-NOTICES.txt`. The supplied license designates no reserved font name. Other fonts are system fallbacks. Lucide includes both ISC and Feather MIT terms.
- Preserve both licenses for `matchit` and `ring`, including nested and source-specific notices. Keep the Unicode data terms, the CDLA-Permissive-2.0 terms for the web PKI roots and the [SQLite public domain statement](https://sqlite.org/copyright.html). Where offered a choice, use MIT or Apache-2.0. Rust's library notices cover additional targets, including the Fortanix SGX dependency, which these two builds do not target.
- Review new runtime code, generated helpers and assets against the original terms, including any notices inside source files. The archive does not include model weights, external clients or system fonts.

Private preview CI compares the extracted license, Rust library notices and platform-specific third-party notices against reviewed SHA-256 digests. The latter include the font digest and package versions. If a check fails, compare the affected files with the previous package and review the upstream changes before updating `scripts/ci-preview.sh`. A matching digest does not check for newly added files outside the inventory.

### Publication

CI scans Git history, extracted files and executable strings with Gitleaks. Packaging also rejects local build paths. Before publishing, review the exact candidate independently for sensitive material and redistribution rights. Obtain explicit approval before changing visibility, tagging or releasing. Rebuild the same revision from the approved tag and compare checksums.

GitHub only supports [private vulnerability reporting](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately) on public repositories. Immediately after an approved visibility change, an administrator should run the following in the repository, then confirm **Report a vulnerability** opens from a non-admin account before releasing. Do not file a test report.

```sh
gh api --method PUT 'repos/{owner}/{repo}/private-vulnerability-reporting'
gh api 'repos/{owner}/{repo}/private-vulnerability-reporting' | jq -e '.enabled == true'
```

## Service contract

`GET /health` reports the package version without authentication. All operations use `POST /api/{op}` with `Authorization: Bearer TOKEN`, `Content-Type: application/json` and a JSON object. The CLI's `api` command is a convenient client. Use `snapshot` to find participant and thread IDs. Most commands require `thread`; an enrolled actor cannot switch threads. Failures use HTTP status codes, with an `error` field for command errors. Timestamps are Unix milliseconds. Budget amounts are integer USD microdollars.

For example, after enrolling a reviewer, send these bodies in order, using the returned identifiers and a fresh nonce per mutation:

```json
{"thread":"THREAD_ID","session":"SESSION_ID","harness":"reviewer","nonce":"register-1"}
```

1. `register` returns a `connection`. Renew it with `heartbeat` every 15 seconds, using `thread` and `connection`. One actor has one live attachment. Never give a fork the previous connection.
2. Include `thread` and `connection` on reads as well as writes so stale sessions fail after a restart. Read `context` and `inbox`. `inbox` returns the oldest 200 outstanding deliveries and eligible requests. If `more`, pass the last ID as `after` for the next page. Reading never acknowledges. `claim` a request with `thread`, `id`, `connection` and `nonce`. Act only after acceptance on the current lease.
3. `finish` with `thread`, `id`, `body`, `connection` and `nonce` to deliver a linked private reply and close your claim together. Use `send` for progress or `ack` to acknowledge a delivery separately. Call `disconnect` with `thread` and `connection` on shutdown. If an outcome is ambiguous, inspect state before retrying.
4. Optionally connect `/ws` and send `{"token":"TOKEN","after":0}` as the first frame, replacing `0` with the last `snapshot.seq`. A `seq` notification means refresh; it carries no message body or work grant. Reconnect from the last snapshot, and fall back to polling. Page `journal` by `before` sequence or `history` by the oldest message ID.

For idle consumers, `POST /api/inbox` accepts `wait_seconds` (0 through 300), exact `topic`, `kind`, `reply_to` and `id`. Waits only return pending deliveries the caller can see. A timeout returns an empty page. If you send `connection`, keep heartbeats separate. Never start work on the strength of a notification or inbox read.

The API is pre-release. Prefer MCP for generic tool clients. Keep clients off the SQL schema. The CLI, dashboard, native extension and MCP must use the same permission checks and transaction boundary. Never route between threads based on a topic match alone.

## Safety regressions

Exercise two competing claimants, an expired lease, duplicate submissions, a disconnected claimant, scoped search and trace deletion. For money changes, race the final dollar and restart with a hold outstanding. Preserve the hold until verified reconciliation. An HTTP retry must not convert a single event twice. Keep all external publication behind explicit commands.
