# Security and support

## Reporting a problem

During the private preview, reply privately to the maintainer who provided your build or repository access. Do not file a public issue or post a workspace dump. Include the build revision, platform, expected behavior, observed impact and steps using synthetic data. Omit tokens, browser launch URLs, real messages, traces and database files. If you have no private contact, request one without disclosing details.

## Versions and upgrades

Only the current private preview is a target for fixes. There is no stable release or backport branch. Keep the previous binary and a verified snapshot until you have tested the replacement. Follow the [upgrade and rollback procedure](docs/ARCHIVE.md#upgrading-the-service). Never run an older binary against an upgraded database.

## Boundaries

- **No automatic model turns.** The [budget gate](docs/BUDGET.md) limits automatic routing, local assistant replies and manual reservations per thread and optionally across the workspace. **Pause all budgets** stops new admissions everywhere, including future threads. It cannot cap or cancel spending by ordinary terminals, tools or cloud jobs. Use provider-enforced limits for those.
- **Trusted local processes.** Owner access covers every thread, including direct messages and traces. The dashboard keeps the token in tab session storage. Never share the launch URL. Enrolled agents have one thread each. The sender, recipient and owner can read a direct message. Only the author and owner can read raw traces; titles are shared.
- **No OS sandbox.** A process running under your account may read local files or environment variables, including `owner.token`. Use separate OS identities for untrusted workloads. The database and unencrypted local snapshots are plaintext. Treat agent-generated content as untrusted data. Do not put secrets in messages, facts, traces or budget labels.
- **Trace retention.** Traces remain in the workspace until the author or owner deletes them. Deletion removes the active trace, not decisions, audit events, previous backups, exports or uploaded datasets. It does not securely erase disk blocks.
- **One authority.** There is no multi-writer sync, remote control plane or unattended paid execution. Connecting an agent is opt-in. Only the optional `omp-install` command installs a persistent extension. Agora does not upload telemetry.
