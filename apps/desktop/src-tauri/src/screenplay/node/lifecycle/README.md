# Node screenplay archive / restore

Status: review / validation. This implements reversible visibility for a node-owned screenplay, using existing D02/D03/D10 facts and ADR-007/008/009/010. No migration or secondary body authority is introduced.

## Contract

- `list_node_screenplays({projectId, workId})` returns a native catalog, including retained archived scripts. Every entry validates the original Document ↔ DocumentNodeLink ↔ owned ScriptVariant ↔ StoryNode identity and Work/Project ownership.
- `mutate_node_screenplay_lifecycle({request})` takes the exact project/work/document/node/variant IDs, all three expected revisions, `action: archive | restore`, and `commandId`.
- Archive changes only Document and owned ScriptVariant status (`draft` → `archived`), increments Document/Variant/Node revisions, and records one primary Document receipt plus a secondary Variant operation in the same session/group/SQLite transaction. Restore reverses status with the same identity and revision checks. `deleted_at` remains NULL.
- Blocks, placements, links, provenance and sealed body revision history remain byte-identical. Existing D10 revision subjects retain their identity; archive is business visibility, not deletion or a new history subject.
- The owner Node must be active and on the Work's current structure template. Available Document/Variant recovery checkpoints block a fresh lifecycle operation. Restore validates the retained script body and complete sealed history before commit. It does not restore a Node, switch a template, discard a recovery draft, unlink, replace or overwrite content.
- An active script blocks D02 node/subtree archive with the correct manager entry. Explicitly archive that script first. An archived script keeps its links and no longer blocks Node archive. Restore the Node explicitly before restoring the script.
- The receipt is the original sealed result. Replay can return a later current catalog (for example, archive receipt after a subsequent restore), without applying the old mutation again. Current owner counters must be at least the counters acknowledged by the original request. Reused command IDs, conflicting revisions, scope changes and broken retained identity fail closed.
- `save.rs` permits archived Document receipt binding only for these two lifecycle command kinds and the known node-script marker. Existing save/create/import/history replay rules retain their active-document gate.

## Verification

`source /workspace/.vss-tools/vss-env.sh` and use a private `CARGO_TARGET_DIR` when sharing the executor.

- `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml screenplay::node::lifecycle::tests`: 7 passed. Real migrated temporary SQLite covers archive/reopen/restore, exact retained body/link/provenance/history bytes, delayed receipt replay, original novel isolation, explicit D02 prerequisite order, revision/scope/key rejection, recovery refusal, invalid retained history, late transactional failure and backwards counter refusal.
- `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml`: 194 passed, 0 failed, 8 ignored interactive transports; completed in 201.67 seconds.
- `cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --tests -- -D warnings`: passed.

The independent Chromium regression `apps/desktop/tests/studio-node-script-lifecycle.mjs` passed all three groups with schema 22 and 71 real native requests. It covers the manager entry, active menu refresh, explicit D02 prerequisite sequence, unchanged original novel/script/history, reopen, a reply lost after native commit, exact-request retry and guarded synthetic close. Linux runs do not establish Windows/Tauri/NTFS/physical IME behavior.
