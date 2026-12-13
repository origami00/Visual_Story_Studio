# D02 node writing navigation

Status: review / validation. Based on `ad382234ed2a9ab463d650d2113440d691b47d9b`.

Existing custom template creation, immutable template selection after use, structure CRUD/history, scene order/card editing, clue setup/payoff and official narrative associations remain authoritative. This change adds navigation across those existing editors; no DDL, ownership assignment or author-content mutation is introduced.

## Entries and identity

- A live bone node offers **打开场景卡**, selecting that exact Node and its actual template level. A scene card offers **在骨架查看此节点**, clearing filters/folding that could otherwise obscure the precise Node.
- Both the bone node and scene card offer **节点正文与剧本 → 读取节点文稿**. The catalog is loaded on demand through existing `list_variants`, rather than loading all variant bodies while simply browsing the bone or cards.
- Every existing active novel variant and owned node script is selected by ID. A non-primary variant is not replaced by the primary; titles and list order never resolve identity. Archived/unsupported targets are not fabricated.
- After the prose save/IME barrier, `resolveNodeWriting` rereads the native catalog and checks exact Node/Variant/Document identity, Work/Project membership, owner/source pointers and expected counters. Script snapshots also check their Document identity/counter and the native owning catalog is reread after the snapshot. Drift requires an explicit catalog refresh.
- Closing the child editor follows its existing unsaved, recovery, pending-receipt and IME guards. A retained origin contains actual Project, Work, novel Document, Chapter and Node IDs plus bone/card mode. Return refreshes the native project and structure, verifies those IDs, then uses the existing document-navigation barrier. It does not infer a novel Document from a Work ID. An unavailable source fails visibly rather than redirecting to another node or manuscript.
- Window quit follows the existing child editor guard and clears the origin without reopening planning. Variant → script / advanced-version transitions keep the original source context.
- Scene drafts and official-association drafts continue to block navigation. New navigation additionally checks composition state in the D02 dialog, including a composition that has not yet changed an author field.

The source novel remains independent of the chosen variant and script; navigation creates no DocumentNodeLink and performs no text conversion.

## Focused verification

From the worktree root, source `/workspace/.vss-tools/vss-env.sh`.

- `pnpm --dir apps/desktop run typecheck`: passed.
- `pnpm --dir apps/desktop run build`: passed.
- `pnpm --dir apps/desktop exec vitest run src/structure/nodeWriting.test.ts src/structure/tree.test.ts src/scenes --maxWorkers=1 --no-file-parallelism`: 78 passed across 10 files, run sequentially. Covers exact non-primary selection, same-title identities, cross-project/work membership, missing/duplicate/stale targets, script snapshot mismatch and ownership changes across reads, plus existing tree/card/order/clue logic.
- `CHROMIUM_PATH=/usr/bin/chromium RUST_TEST_THREADS=1 node apps/desktop/tests/studio-node-writing-navigation.mjs`: all four groups passed with schema 25 and 57 browser-driven native requests, plus native product commands used for synthetic setup and independent saved-state checks. It seeds a custom three-level structure, two same-title nodes, distinct variant bodies and same-title scripts, and uses two real manuscripts. It also verifies synthetic window close through the real variant unsaved-save barrier without reopening planning. Only the second-manuscript setup reuses the existing synthetic fixture command; navigation, variant/script reads and writes use product commands.

No full test suite was rerun for this frontend-only change. Linux and synthetic composition events do not establish packaged Windows/Tauri, NTFS or physical IME validation.
