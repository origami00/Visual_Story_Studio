# P0-06-SEARCH — native project search and stable references

State: review. Role: D02/E01 search integration. Base: fd59d4f. Independent review of #84 / 0656970 found no new P0/P1 blocker in the event lifecycle changes; direct service checks are recorded below. No new DDL, dependency changes, index database, command receipts, revision operations or body logs.

## Integration contract

`src/search/ProjectSearch.tsx` exports `ProjectSearch({projectId, documentId, workId, onClose, onNavigate, api?})`. `src/search/navigation.ts` separately exports `SearchNavigationTarget`, `NavigationContext`, `SearchReference`, `SearchKind`, and `SearchNavigator`; `src/search/index.ts` reexports the public surface.

Main entry integration belongs to the controller. Register `.manage(project_search::runtime::SearchState::default())` and the eight `host::project_search` handlers: `project_search_catalog`, `project_search`, `project_search_page`, `project_search_resolve`, `project_search_follow`, `project_search_return`, `project_search_cancel`, `project_search_release`. Module declarations are provided. All handlers require the main window; all reads use the current native active Project and file identity verification. Cancellation uses independent SearchState and does not wait for the Desktop store mutex.

Host navigation must pass its existing unsaved/IME barrier, then validate the target identity and expected version against the shown native view. The component resolves immediately before opening a hit or following a reference. Never locate a target by title. `sha256` is a JCS search projection digest, not the editor's manuscript hash. Source and destination changes invalidate previous evidence. URIs contain only project/kind/entity/optional occurrence UUIDs.

- `text.id` is DocumentItem. Context carries work/document/chapter placement, block ID/revision, and optional node/variant IDs. `chapterId` is the stable DocumentItem placement, as used by the existing prose editor; `chapter.id` is DocumentSection.
- `contentVariant.id` is ContentVariant; null occurrence is its metadata; non-null occurrence is ContentVariantItem. A block may be read through an active referencing variant while its original owner is retained as historical data.
- Selection offsets are UTF-16 code units in the LF-normalized named field. Slash paths name authored metadata fields. Body `text` spans are not offsets in a whole-work concatenation. Comment `quote` spans refer only to the stored excerpt; following a verified Text reference returns the actual body span.
- `document` return targets are resolved fresh against the original source document. A deleted/archived original scope cannot be returned to silently.

## Read semantics and bounds

One search captures all selected providers under one SQLite read transaction; pages use only its bounded captured hits, without holding a read lock. `resolve` and `follow` use a new read transaction, reread the canonical target, verify active scope, revision, projection hash, exact literal text and UTF-16 position, and reread typed relationship edges. Destination hashes participate in reference IDs. No shared database writes occur, including D10 commands/operations.

Search is case-sensitive exact literal, nonblank 1–256 UTF-16 units. CRLF/CR are viewed as LF. Each field contributes its first match. Types cover works, documents, chapter sections, prose/screenplay body placements, authored structure/scene/clue fields, events, characters, lore, worlds, timelines, setting rules and variant metadata/body occurrences. Comments are enabled only when both canonical comment and anchor tables exist; their attached body references require the annotation fingerprint, original raw body hash/revision, UTF-16 boundary, quote, prefix and suffix to match. Orphans remain searchable excerpts without a body location.

Work filtering uses canonical ownership or active Work usage. World filtering uses direct World ownership, event Timeline assignment, or recorded Lore usage; it does not infer a World from a title. Work-associated World rules and project rules are included as applicable. Filter scope and source scope are rechecked on resolve.

Caps: 500 captured hits, 50 per page, 25,000 scanned rows, 64 MiB scanned encoded values, 8 MiB combined encoded record, 256 authored fields with depth 8, 8,192 structural JSON tokens before parsing and bounded traversal/key/path allocation, 80 Unicode scalar context characters each side, 3-second cooperative scan budget. SQL bounds large source values before constructing a JSON projection. Unsupported/oversize records increment `skipped`; row/byte/time/hit caps set `limited`. The UI explicitly identifies incomplete results, including empty partial searches. Reference traversal is one hop, capped at 100 results, 301 candidate edges, 64 KiB per relation context, 64 MiB decoded fields and 3-second cooperative budget. SQLite interrupt handles provide prompt cancellation during native query execution; the read's guard detaches the handle before the Desktop lock is released, preventing a delayed cancel from interrupting a later writer.

At most four cached snapshots and four queued/running searches; snapshots become unreadable after 180 seconds and are pruned on service access. Cached values contain bounded snippets, query and catalog, never full manuscript records. Catalogs cap each list at 2,000 and each label at 1,024 bytes. Cancel removes published snippets, blocks late publish and keeps only a bounded UUID tombstone; release removes its snapshot; starting another project purges prior project cache and interrupts prior jobs. React cancels/releases on close, unmount, new scope or new search, drops displayed old results, ignores late replies and releases their snapshots. A future shell integration must preserve this component lifecycle when closing/switching projects.

## Validation

Only synthetic data. Linux service/Chromium checks do not establish Windows WebView or trusted file binding behavior. A shared Cargo target was observed returning Runner schema 013 for this tree's 012 source; this evidence was rejected and final checks use the isolated target `/workspace/.vss-tools/vss-editor-search-target`.

Executed on Linux with synthetic projects:

- `source /workspace/.vss-tools/vss-env.sh`; `pnpm install --offline --frozen-lockfile`: unchanged lockfile, passed.
- `pnpm typecheck`: passed. `pnpm test`: 32 files / 242 tests passed. `pnpm build`: passed. Search is an exported component for controller entry integration; the production entry has intentionally not yet imported it.
- Isolated `CARGO_TARGET_DIR=/workspace/.vss-tools/vss-editor-search-target cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml project_search -- --nocapture`: 7 passed, 1 ignored bridge explicitly driven by the React test.
- `CARGO_TARGET_DIR=/workspace/.vss-tools/vss-editor-search-target node tests/search-sqlite.mjs` from apps/desktop: passed all four groups: real SQLite capture/LF UTF-16 resolve/fresh reference following; stale evidence block/type/world filter/return; cancelled-cache and late React reply protection; 600px layout/close/unmount release/no console errors. Uses system Chromium via `PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH`.
- #84 review regression: `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml events::tests -- --nocapture` 7 passed again using the isolated build directory.

Windows cross compilation, real Windows WebView, native project picker/binding lifecycle, main-entry navigation barrier and combined-shell integration remain controller validation. No push or PR was performed. Native commit: a2804b658c60e150b2b6898cdae6ee0c463e278e. The ignored `project_search::tests::bridge` test is driven explicitly by `tests/search-sqlite.mjs`; it is a local stdio fixture with no network listener or shipping command registration.
