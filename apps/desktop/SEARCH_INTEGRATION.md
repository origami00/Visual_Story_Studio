# Studio search integration (#21 / #29)

## Resume a search after visiting a result

P0-06-SEARCH-RETURN extends the Development build at `6208499`. After
opening a result, following a reference or inspecting a relationship step,
use **视图 → 继续上次搜索**. The window rechecks the original source, filters
and mode, runs a new search and focuses the previously selected row. Press
↑ or ↓ to continue across pages, Enter to inspect the next result and Enter
again to open it. **返回搜索前的文档** refers to the original manuscript
even after visiting several results.

The window retains one in-memory `SearchResume` for the open project. It
contains the search text, filter IDs, source IDs, mode, page offset and row
identity. Closing the dialog releases the native request and snapshot.
**取消并释放** also clears the bookmark. If the original scope is unavailable,
choose **清除上次搜索** to discard the bookmark. A new search dialog starts blank.
Closing the project or reloading the application discards the bookmark.
There is no new file, database table or browser storage key.

A fresh capture can assign a different UUID or move a row. Check the old page
first, then the rest of the bounded capture when necessary. Match on placement,
revision, projection digest, field and span. Relationship hits also bind the
seed and ordered edge IDs. Only a fresh native resolution can show a preview.
If the match changed or disappeared, the user chooses from the current results.
An unavailable filter blocks replay until the user explicitly selects a new
scope. Editing the query or filters discards visible results and interrupts any
pending replay. Returning to the source passes `'origin'` as the optional third
navigator argument after requesting the same native verification as before.

Run `pnpm test --maxWorkers=2 src/search`, `node tests/studio-search-resume.mjs`
and `node tests/studio-search-resume-ime.mjs` from `apps/desktop`. For the
built frontend, run `pnpm build` first and set `VSS_STUDIO_DIST=1` when
running the browser tests. The IME test covers candidate keys, native form
submission, dialog dismissal and focus after a stale result. It simulates
composition in Chromium. Verify the Windows input method in WebView2 separately.

## Integration history

The sections below describe earlier integrations and their test results.
The [2026-12-27 integration report](../../docs/development/reports/cloud-20261227.md)
records later support for document and chapter titles, script and variant
placements, annotations, scene fields and event functions.

The initial integration at `3e28eb1` merged `697dc8f` with `--no-ff` and
left migrations, dependencies, workflows, export, backup and close policy unchanged.

### Entry and identity

Studio View menu and command palette expose **项目搜索与引用** and
**跨作品与世界关系检索**. Both mount `search/StudioSearchDialog.tsx` and the
same read-only native search service. Tauri registers its eight commands and
manages `SearchState`. Creating/opening/closing a project invalidates cached
projections and in-flight leases. The service does not acquire project authority
from frontend text, file paths, offsets, or labels.

`search/navigation.ts` exports `SearchNavigationTarget`, `NavigationContext`,
`SearchReference`, and `SearchNavigator`. The second, optional navigator argument
is a resolver callback returning a fresh verified target. Studio applies the
existing writer save/IME barrier, calls this resolver, refreshes the native
project and target view, calls the resolver again, and then chooses the exact
native document and entity. Failed saves and failed identity/span checks leave
the current editor in place. Cancellation invalidates the navigation epoch.

`search/prepareLocation.ts` validates supported view fields and prepares native
read results. Optional initial IDs and initial data on domain panels prevent
selecting a same-name or first-list item while lazy views mount. The UI only
focuses and selects existing DOM text or the editor's LF UTF-16 span; it never
assigns creative body text to a DOM field.

### Exact destinations

Supported destinations in this integration:

* Ordinary prose `DocumentItem` text, including another work/document, and
  verified plain-document references. Work/document/item/revision and exact
  normalized text span must match.
* Work title/description cards; character canonical title/description/type,
  aliases and profile fields; character work occurrence name, role and local
  profile; lore title/description/type, attribute names/values and sources.
* World and setting-rule title/description; event title/description/category;
  timeline title/description; story-node title/summary/notes/custom attributes.
* Semantic evidence seeds, each recorded relationship step, final targets, and
  supported stable-reference destinations use the same navigation gate.

The native search covers more types than these destination views. Chapter
section titles, script/variant body placements, variant metadata, comments as
panels, document title hits, event function lists, and scene-specific fields
currently show an explicit unsupported-location message. Their verified context
and supported references remain usable. A comment's verified Text reference
can locate prose; its quote is never treated as an inferred body offset.
No unsupported destination silently opens a directory or first entity.

Return-to-source uses saved project/document/item IDs and a fresh native project
read. Archived/deleted works and hidden chapters cannot be chosen through this
path. Search data and snippets are released on cancellation and dialog unmount.

### Studio merge and exact D02 documents

The initial `405827f` delivery was based on `3e28eb1` and did not import the D02
commit separately. This integration now starts at `cb4bc4c`, retaining its actual
D02 document routing, diagnostics, node screenplays, document utilities, advanced
history, media/context actions, and guarded auxiliary-window command handler.
All existing native handlers are retained, with the eight search commands added
inside that same guard and exactly one managed `SearchState`.

Story-node navigation passes an explicit document ID to `structures.read`. It
uses the target's verified document when present, otherwise the writer's current
document when it belongs to the target work. For a different work only a native,
unambiguous `WorkSummary.documentId` is usable; a multi-document ambiguity is
reported and requires opening the intended manuscript first. The returned view's
work/document identity is checked before it can become initial data. No first
projection is guessed for a search target.

`StoryInitialLocation.documentId`, when provided, selects that precise projection.
The optional `initialCastWorkId` filters character occurrences separately from
`initialWorkId`, which remains the existing story-work context hint. A character
occurrence in another work therefore does not silently change its writer-document
binding. Search-opened story tools preserve the four-argument `onNavigate` and the
save/IME/confirmation gate used by diagnostics. Diagnostic initial IDs, archived
locations, node scripts, and the parent-dialog-before-child mount ordering remain.

The expanded node regression imports a second synthetic novel in the same work,
finds its exact body through Studio, and then locates a shared story node while
asserting the editor still binds that second document's `DocumentItem`. It also
reopens the database, checks the exact document-scoped structure read, and opens
semantic search through the command palette. Both search regressions are included
in `tests/windows-candidate.mjs`; the shared default fixture timeout is unchanged.

### Validation

Linux, synthetic projects only. `pnpm typecheck`, 414 Vitest tests, and the
production build passed. The first actual Studio → Rust/SQLite → exact LF UTF-16
prose selection → dropped/reopened database connection flow passed on schema 21
(19 frontend requests). Native search regressions passed: 14 tests, one bridge test intentionally ignored
(the actual UI drives it). This includes project close invalidating cached content
and in-flight snapshot publication. The shared Studio cleanup regression also
passed after cherry-picking `9e18148` (adapted here as `02bfb59`). Search integration
callers explicitly use a 900000ms fixture startup allowance; the shared default is
unchanged. The expanded `tests/studio-search.mjs` flow passed on schema 21 with 148 frontend
requests: failed-save input retention, stale-hit rejection, exact cross-document
body selection and reopen, same-name character identity, lore attribute/rule/event/
timeline fields, recorded two-hop worlds, character work occurrences, semantic
work cards, cancellation with a deliberately delayed response and native snapshot
removal, real chapter Archive/Restore followed by zero fresh hidden-text hits,
unsupported document-title refusal, work-archive refusal, and a final real database
reopen. Chapter setup and visibility changes use the existing native chapter
service and receipts; an unsectioned legacy item is not mistaken for a section.

`tests/studio-search-node.mjs` passed with 19 frontend requests: native structural
creation, exact mixed-CRLF/astral field selection on a story node, native document
binding, database reopen, and command-palette opening of semantic search. The
palette is opened through the enabled Help menu after project startup settles.
Both flows use the real Studio frontend and Rust core over a synthetic test-only
transport. Window-event callbacks are simulated; this is not Windows/WebView2
runtime validation. The screenshot `/tmp/vss-studio-search-21-29.png` was inspected:
the real Studio dialog shows the recorded semantic path without debug content.

After setting a checkout-specific `CARGO_TARGET_DIR`, prewarm the same manifest
before running the browser flows (from `apps/desktop`):

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-run
node tests/studio-search.mjs
node tests/studio-search-node.mjs
```

Set `CHROMIUM_PATH` when a local browser executable is needed. The test-only fixed
seed/fault/visibility commands are not Tauri product commands and accept no SQL or
creative-body payload from the browser.

The original `3e28eb1` combination had an existing Atlas `collapsible_if` warning.
On the newer base, `narrative_diagnostics.rs::observe` argument cleanup is assigned
to a separate owner; this integration deliberately does not alter that function.
Current merge validation is recorded with the final delivery. Windows runtime
checks belong to the Windows candidate pipeline, not this Linux service harness.

### Combination validation (`cb4bc4c` + search)

Linux, synthetic data, Rust 1.100; actual migration lineage is schema 23.

| Check | Actual result |
| --- | --- |
| Offline frozen install | Passed, unchanged lockfile |
| TypeScript | Passed |
| Vitest | 450 tests / 66 files passed |
| Production frontend build | Passed |
| Native test compilation | `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --no-run` passed |
| Native search | 15 passed, one bridge test intentionally ignored |
| Full Studio search | 148 frontend requests passed |
| Exact second-document / node / palette | 41 frontend requests passed |
| Existing full Studio diagnostics | 54 frontend requests passed |
| Existing node screenplay workflow | 65 frontend requests passed |
| Rust formatting | Passed after ordering the added module declaration |
| Windows candidate manifest | Syntax checked; both search tests registered, same default-target fixture invocation prewarmed |

The 41-request node flow additionally creates a real novel variant and node-owned
screenplay through their native services. It checks literal lookup, fresh resolve,
and follow in both directions for Document ↔ StoryNode and source novel variant ↔
script variant. Studio follows the script document's recorded node reference to
the exact node while retaining the selected second novel document; it does not
open a script homepage as an exact text location. These direct native assertions
are additional to the reported frontend request count.

Strict `cargo clippy --tests -- -D warnings` reports exactly the already assigned
`narrative_diagnostics.rs:135` `observe` argument-count warning (8/7); no search
warning was emitted. That function is unchanged here. Windows execution was not
performed on Linux; the candidate pipeline remains the Windows authority.

The node-screenplay lifecycle owner confirmed that retained archived documents
and script variants use `status='archived'` while `deleted_at` remains NULL; restore
sets `draft` and advances Document/Variant/Node revisions without rewriting body,
links, source or old history. Search now applies `d.status<>'archived'` to document
titles, document text, chapters, comments and the source-scope catalog check.
Variant providers already apply the corresponding active-status predicate.
Resolve/follow use the same provider membership checks. No linked novel is hidden
merely because an unrelated associated node is archived, and no relationship rows
are deleted.

The added native regression verifies retained document title/body/chapter absence,
source-scope refusal, stale captured hits even after restore, unchanged body bytes
and NULL deletion state. The 41-request Studio node regression now also verifies
archived script Document/Variant zero fresh hits, old document/reverse-proof refusal,
archived source rejection, filtered live-node references, and restored resolution.
Its fixed test-only transition applies the lifecycle owner's agreed atomic status
and revision shape; it is not a claim that the separate producer implementation
has been imported. Once that producer is integrated, these same read assertions
can use its command instead. Search adds no lifecycle writer or authority store.

All work and validation were local. No PR, push, Actions dispatch or rerun occurred.
