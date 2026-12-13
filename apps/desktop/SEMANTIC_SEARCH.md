# Batch 29 — offline cross-Work / cross-World semantic retrieval

State: review. Role: D02/E01. Branch: `codex/vss-semantic-cloud-20261213`, based on #21 `eb4244e96521a058bb6988b288ad041c3c9062a0`. Formal scope is the current development plan's batch 29 and the frozen canonical identities, typed relationships and timeline semantics. No DDL, dependency, network embedding, independent authority, command receipts or manuscript logs.

## Controller entry and navigation

Import `SemanticSearch` from `src/search`; props are the same `projectId`, `documentId`, `workId`, `onClose`, `onNavigate`, optional `api` as `ProjectSearch`. The controller owns the shared entry. It uses the existing eight #21 native handlers and SearchState; no new Tauri registration is required. `Query.mode` is optional and defaults to `literal`; the new component sends `semantic`. Existing literal callers remain valid.

`SearchNavigationTarget` remains separately exported. A Character target with null occurrence is the shared canonical Character; a non-null occurrence is CharacterWorkLink, with `context.workId`, `usageId`, and `usageRevision`. Verify both the canonical Character revision and the usage revision when showing a Work-local name/profile. Other kinds retain #21's contract. The host must use its unsaved/IME barrier and expected native identities/revisions before showing a destination.

Semantic hits optionally contain `evidence: {seed, steps}`. The seed has a genuine exact text span (including aliases or Work display names). Each step contains the native reference ID, relationship direction/type/context and freshly hashed destination. Related hits do not manufacture a matching passage: their selection is null except for an independently verified body anchor. The UI distinguishes relationship results and displays the original excerpt and each recorded step. Opening a seed, step or final target resolves the entire proof again.

## Meaning, scope and limits

This is deterministic retrieval through recorded business relationships. It starts with exact case-sensitive text in names, aliases, prose or authored fields, then follows explicit typed relationships. Same names, similar passages, calendar labels and guessed chronology never create an edge. It does not claim natural-language understanding or probabilistic similarity.

All seeds, traversed nodes and destinations stay in the active native Project and selected Work/World scope. The type filter selects result kinds while other permitted kinds may supply evidence. The Work and World filters constrain the whole path. The original return document is still resolved fresh from the authorized source scope. Existing main-window and native file-binding checks remain in place; no separate ACL or user authority is invented.

Paths include shared and Work-local character identity/usage, explicit character/lore/event/node/variant relations and usages, document/body ownership, World/Timeline hierarchy, EventTime assignment, TimeRelation, Timeline branch event, TimelineTransfer and character-relation start/end events. Archived/deleted canonical endpoints or transfer triggers cannot serve as live bridges. Unrelated bodies mentioning a name do not acquire a character association.

One SQLite read transaction captures text seeds and paths. Pages keep that captured view; opening a result rechecks the seed's exact UTF-16/LF span, revision and projection hash, every relationship ID/context/direction, every intermediate target and the final target. Changes reject old navigation evidence and require a new search; pages are explicitly captured results, not a live view. Reference IDs also include destination projection hashes.

The #21 bounds remain (500 results, 50 per page, 64 MiB seed scan, 8 MiB encoded record, bounded JSON structure and text context). Semantic expansion adds at most 32 distinct seed roots, 64 expanded nodes, two relationship steps, a shared 64 MiB decoded-string traversal budget and a six-second cooperative budget including the seed phase. Caps produce `limited`/partial results. These are cooperative bounds; SQLite interrupt handles cancel long native query execution. Scope probes select only existence via existing primary/usage indexes and do not decode bodies again. Immutable SQL templates are cached without project data.

Four snapshots/requests and 180-second access expiry remain. Caches contain bounded hits/evidence, never full records. Cancel/release invalidates both cached snapshots and in-flight read leases for resolve/follow/return; the connection interrupt is detached before the Desktop mutex is released, so a later writer cannot receive an old interrupt. Closing, unmounting, changing scope or searching again clears displayed evidence and releases the native cache; late UI replies cannot repopulate it.

## Evidence

Only synthetic SQLite projects and Linux Chromium. Commits: `5c5f6fc` initial path retrieval/cancellable read leases; `3eb4300` local names and explicit temporal/transfer paths. `6223327` adds indexed scope probes and immutable SQL templates.

- Isolated target `/workspace/.vss-tools/vss-editor-search-target` avoids the independently observed shared-target Runner mismatch.
- Native `project_search` suite after the indexed-membership optimization: 13 passed, 1 ignored stdio adapter explicitly driven by the browser tests. Cases cover canonical/Work-local alias evidence, cross-Work and two-step cross-World paths, same-name non-association, relation/alias/usage/time/transfer changes, archived bridges, scope, UTF-16/LF, large records/JSON, caps, cancellation and subsequent writes.
- `pnpm typecheck` and `pnpm build`: passed. The test fixture bundles the exported semantic component directly; the production shared entry intentionally remains controller-owned.
- `node tests/semantic-sqlite.mjs` through actual Rust and temporary SQLite: three groups passed — alias/Work path plus seed/step/final opens; two-step World evidence and full-path filter; changed edge rejection, fresh original return and close release.
- `node tests/search-sqlite.mjs`: four literal-search regression groups passed, including an asynchronously checked fresh return revision after body modification.
- A direct run of the long-line / oversize / 500-page fixture using Python `resource.getrusage(RUSAGE_CHILDREN)` observed peak RSS 88,388 KiB (about 86 MiB), 6.82 seconds, test passed. This includes synthetic setup and input buffers; it is not a claimed universal process memory ceiling.
- Strict `cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --tests -- -D warnings` passed after mechanical style cleanup; affected cancellation tests 2/2 and structure/variant/screenplay/annotation read test 1/1 passed again.
- #21's unchanged 242 frontend unit tests and independent seven event-lifecycle tests remain evidence at their recorded head. No unrelated full suite was repeated.

Windows compilation/WebView, actual file picker/binding lifecycle, controller navigation barriers and the combined shell remain controller validation. No push, PR or production data use.
