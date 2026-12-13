# P2-28: saved closed payoff paths

Status: review / validation. Extends the existing read-only narrative observations, not a writing constraint or a story-quality grade.

## Rule and scope

`clue_closed_payoff_path` reports a closed path formed only by explicitly saved D02 clue → payoff-target IDs among active nodes of the current Work. Native D02 validates the original clues and matching relation membership before these facts are consumed. Open clues, archived endpoints, inferred relationships, coincident titles and free-text guesses do not produce edges. The existing `clue_open`, `clue_archived_payoff` and same-parent `clue_earlier_payoff` observations remain separate and unchanged.

The observation says exactly that the stored references return to their starting node. It does **not** conclude that events happen cyclically, a payoff is impossible, reading order is wrong or the author should change anything. Its question explicitly allows intentional loops, echoes, flashbacks and parallel narrative. A backwards but acyclic sequence does not trigger this rule. No author-intent classifier is invented from notes or prose.

The implementation uses iterative strongly connected components, then one deterministic concrete closed path per mutually connected group. It never enumerates all cycles. Node IDs and stable clue IDs resolve identity; traversal does not use creation time, tree order, titles or world time. One-way bridges do not merge groups. Parallel clues remain independent records, so changing one cannot silently clear another.

Each displayed step has the original clue location plus its actual target Node location, saved text and endpoint revisions. Existing native snapshot/recheck gates and the existing precise clue editor route handle navigation. An author can preserve the loop, explicitly reopen/rebind a clue in D02, then recheck. The reader changes no text, links, metadata, history or receipts. No DDL/D10/schema or frontend contract changes are introduced.

The rule set fingerprint advances to `vss.narrative_observations.v2`, requiring new evidence after a rule-set update even if saved author facts are otherwise identical. This is an observation-rule version, not a project schema migration.

## Focused validation

Source `/workspace/.vss-tools/vss-env.sh`; use `RUST_TEST_THREADS=1` and the assigned private Cargo target directory on a shared executor.

- `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml narrative_diagnostics -- --test-threads=1`: 21 passed, 0 failed, 3 ignored interactive transports. Includes seven new tests with real migrated SQLite producers, reopen/read-only state, cross-parent references, exact original clue IDs, shared edges, archived references, stale evidence, Work/Project isolation, a 4096-node iterative path, separate components, deterministic witnesses and old-format exclusion.
- `cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --tests -- -D warnings`: passed.
- `CHROMIUM_PATH=/usr/bin/chromium RUST_TEST_THREADS=1 node apps/desktop/tests/narrative-diagnostics-clue-paths.mjs`: all three groups passed, schema 25, 38 browser-driven native requests plus native setup/readback commands. Independent Studio/Rust/SQLite flow covers same-title nodes in different branches, exact source-clue editing/recheck, intentional branch reorder with stale-proof refusal, stable SQLite reopen and a second real manuscript. The existing second-manuscript fixture only seeds that document; clues, relationships, edits, diagnostic reads and navigation use product commands.

No full test suite is required for this focused reader change. Linux/Chromium and synthetic data do not establish packaged Windows/Tauri, NTFS or physical IME validation.
