# Snapshots, recovery and trace sharing

[Local backup and restore](#local-only) | [Upgrade](#upgrading-the-service) | [Roll back](#rolling-back-an-upgrade) | [Bucket backup](#optional-encrypted-hugging-face-bucket) | [Share one trace](#share-one-reviewed-sts-session)

Use `agora archive` from the local owner's shell, without `AGORA_TOKEN`. Use `--home PATH` or `AGORA_HOME` to select the source workspace. These are local filesystem operations, not service requests: `--url` and `--thread` do not select a workspace or trace. Keep the workspace, backup storage and keys out of untrusted agents' filesystem access. The environment check helps avoid mistakes; it is not an OS sandbox.

## Local only

```sh
agora archive snapshot ./friday
agora archive verify ./friday
agora archive restore ./friday ./recovered
agora --home ./recovered serve
```

Snapshot works while Agora runs. It saves committed state, including data still in the SQLite WAL, as a portable `snapshot.sqlite` and a `manifest.json` completion record. **These files are plaintext.** Keep both together in private storage. The database includes private messages, steering instructions, memory revisions, raw traces, budgets and any secrets pasted into them.

A snapshot does not include `owner.token`, enrollment bearer secrets, plugins, omp session files or other files outside the database. In particular, [Remote](REMOTE.md) stores its Space configuration, browser pairings and notification settings separately in `remote.json`. Neither a snapshot nor a Bucket backup includes that file. The Space itself is not a workspace backup.

For an **encrypted local snapshot**, install [age](https://age-encryption.org/). Generate an identity once, keep it separate from the backup and store a recovery copy securely. Use its public key for snapshots:

```sh
age-keygen -o ./agora-identity.txt
agora archive snapshot ./friday-encrypted --recipient "$(age-keygen -y ./agora-identity.txt)"
agora archive verify ./friday-encrypted --identity ./agora-identity.txt
agora archive restore ./friday-encrypted ./recovered --identity ./agora-identity.txt
```

Repeat `--recipient` for additional public keys; any one matching identity can restore. Only `snapshot.age` and `manifest.age` go into the output directory, in the same format as a private Bucket backup. Keep both files together. No Hub account or network is needed. Snapshot creation uses private temporary space on the local machine for plaintext. Restore requires `--identity` for encrypted snapshots; omit it for plaintext. A missing file, wrong key or failed encryption or verification stops the operation without falling back to another format.

Restore is offline. The output directory must **not exist**, even if empty; its parent must exist. Use a filesystem that supports hard links. Agora checks the manifest, size, SHA-256, application, schema, SQLite integrity and foreign keys before installing the database. Checksums and encryption do not authenticate the sender: anyone with the public key can encrypt a replacement. Only restore a trusted snapshot. Never point `serve` at a snapshot or copy a live `agora.db` by itself.

`verify` runs the same offline restore checks, including actor safety checks and migrations, on a private temporary copy. It does not install a workspace or change the source. Allow temporary disk space for plaintext, migration journals and, for encrypted snapshots, a ciphertext copy. Temporary files are removed on success or error, not securely erased. Use trusted snapshots and private temporary storage.

Success prints one JSON object with the original schema version and row counts. `facts` includes all fact revisions, `documents` counts current non-deleted documents and `memory_revisions` includes their history and deleted entries. Failure exits nonzero without a report. Verification does not authenticate the source, pin a Bucket generation, test the destination filesystem or start the service. Still test a full restore.

**Before switching over**, stop external workers. If retiring a workspace with Remote enabled, run `agora remote disable` against the original service before stopping it. This revokes browser access but keeps the Space. Then stop the old service. A snapshot is a point in time, not a merge: later actions may already have happened outside Agora. Recovery does not disable the original workspace. On the recovered copy:

- The first `serve` creates a new owner credential. Run `agora --home ./recovered open` from another terminal. Re-enroll agents and replace their tokens. Old agent identities remain in history but are revoked; a reused name is not the same identity.
- [Cross-thread knowledge grants](CLI.md#search-across-work-threads) are cleared. Review sources before granting access again.
- Remote starts off. Do not copy the old owner token or pairing file. To use Remote again, [set it up](REMOTE.md#connect-your-computer) with an unused Space name (`agora remote setup --name NAME`), pair browsers again and reconfigure any [phone notifications](REMOTE.md#phone-notifications). Setup cannot adopt or overwrite the old Space.
- The workspace and all thread budgets are paused. Rules and ledgers remain. Local assistants are disabled and their queued requests are released to ordinary subscribers. At startup, live leases expire and unresolved claims and reservations become uncertain. Verify outcomes and costs against external systems, then resolve and settle outstanding work. Resume only the thread budgets and assistants you want. Finally lift the workspace pause with **Resume workspace** or `agora --home ./recovered resume-all`.

### Upgrading the service

1. Stop agents, external workers and any other writers. Stop `serve` with Ctrl+C. Keep the old binary in its own directory. From a private directory outside the workspace, run the **old** binary's `archive snapshot ./before-upgrade` and `archive verify ./before-upgrade`. Use the same `--home` each time if you changed the default. Protect the plaintext snapshot or use the encrypted commands above.
2. Extract the [new preview](START.md) separately. Run its `archive verify ./before-upgrade` before starting it on your data. If verification fails, keep using the old version and investigate before upgrading.
3. Start the new binary with `serve` on the existing workspace. Startup applies pending migrations. Inspect the latest messages, archived replies, facts and spending totals before restarting workers. Resolve any uncertain outcomes first. If you installed automatic omp links, rerun `omp-install` from the new binary and start fresh sessions.
4. If you use Remote, run `agora remote update` against the upgraded service and refresh the Space in the same browser. Unlike a restore, an in-place upgrade keeps approved pairings and their expiry. Review access for new omp sessions. See [Remote recovery](REMOTE.md#disconnect-or-recover) if verification is interrupted.

### Rolling back an upgrade

Keep the previous binary and a verified pre-upgrade snapshot. Stop both versions and all workers. Use the **previous binary** to restore that snapshot to a new directory, then run that binary with `--home` pointing at the restored directory. Never open the upgraded database with the older binary. Check the last messages, archived deliveries and budget totals before following the recovery steps above. Reconcile anything that happened since the snapshot separately.

## Optional encrypted Hugging Face Bucket

[Enable Hub access](CLI.md#source-installer) with `agora hf enable` on each machine that backs up or recovers data. Use a current `hf` CLI with `hf cp` and JSON `info`, and install [age](https://age-encryption.org/). Authenticate with `hf auth login`. Keep the identity file **separate from the backup** and store a recovery copy securely. Use an existing private Bucket or create one explicitly:

```sh
hf buckets create me/agora-backups --private
age-keygen -o ./agora-identity.txt
age-keygen -y ./agora-identity.txt
agora archive backup me/agora-backups --recipient AGE_PUBLIC_KEY
```

Replace `me` with the actual namespace and `AGE_PUBLIC_KEY` with the `age1…` public key. Repeat `--recipient` for additional recipients; any one can decrypt. No plaintext snapshot or manifest goes to the Bucket. Backup uploads a fresh encrypted generation, reads the payload back to verify it, then uploads and verifies the encrypted completion manifest. This uses temporary local disk, Hub storage and download bandwidth. It neither prunes older generations nor starts a sync job.

**Save the printed generation hash somewhere trusted** alongside the date and workspace name. Use the exact hash to recover on a clean machine:

```sh
agora archive recover me/agora-backups GENERATION ./recovered --identity ./agora-identity.txt
```

Use the same switch-over procedure as local restore. Test recovery before relying on a backup. `hf buckets list me/agora-backups/agora/v1 -R` lists objects if you need to inspect generations. A generation requires both `snapshot.age` and `manifest.age`; interrupted uploads may leave partial objects. Pick an earlier known-good generation if verification fails. There is no automatic “latest” fallback. Bucket contents are mutable; anyone who has the public key can encrypt a different snapshot, so prefer a generation hash you recorded independently.

## Share one reviewed STS session

For a **text-only derivative**, open **Traces > Inspect > Prepare text export**. Nothing is selected initially. Pick the user and assistant messages to include and edit out private content. **Preview export** shows the exact [STS JSONL](https://huggingface.co/docs/hub/session-traces-format) and its SHA-256. The new session uses a fresh ID and `agora` as its harness. It excludes original identifiers, metadata, model names, timestamps, reasoning, system messages, tool calls and results. Selected text itself may still contain private data. Check it before downloading.

The browser never uploads a session. After review, you can optionally enter an existing private dataset ID to get a command pinned to the downloaded bytes. If you want to upload it, enable private transfers with `agora hf enable`, sign in with `hf auth login` and run the command from the download directory. The original trace is unchanged.

For an **exact copy** instead, supply both IDs to the CLI. This includes all raw fields. The output file must be new.

```sh
agora archive export-trace THREAD_ID TRACE_ID ./review.jsonl
```

Read and redact the file, including tool inputs and outputs, reasoning, credentials, private messages and injected context. Keep it valid STS. Agora checks the format, **not** whether it is safe to share. After reviewing the final bytes, compute their SHA-256 (`shasum -a 256 ./review.jsonl` on macOS, `sha256sum ./review.jsonl` on Linux). Upload is separate, in **plaintext**, to an existing private dataset:

```sh
agora archive upload-trace ./review.jsonl me/reviewed-sessions --reviewed-sha256 REVIEWED_DIGEST
```

The digest must match the bytes uploaded. Each invocation writes one new `sessions/*.jsonl` file; no other sessions are included. Dataset history can retain previously uploaded content even after deletion. Both Hub workflows check the exact destination and private visibility before transfer. Agora never changes visibility. Making a destination public on the Hub can expose every file there. Keep backups private and separate from any examples you choose to publish.

[Data Studio](https://huggingface.co/docs/hub/agent-traces) requires a PRO account or an Enterprise Hub organization to view private datasets. If the viewer is unavailable, keep the dataset private. Download the file, compare its SHA-256 with the reviewed digest and open it locally under **Traces > Import trace**.
