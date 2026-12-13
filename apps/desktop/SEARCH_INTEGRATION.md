# Studio search integration (#21 / #29)

Base: `3e28eb1`; merges `697dc8f` with `--no-ff`. No migration, dependency,
workflow, export, backup, or close-policy import is included.

## Entry and identity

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

## Exact destinations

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

## D02 follow-up (read-only review of `4bfd15f`)

This branch does not merge that commit. Its useful independent adjustment is to
carry the selected `documentId` through `structures.read/edit/history`, native
host optional `document_id`, and structure mutation/read/history validation,
then use native exact BodyLink targets rather than work-wide active-document
assumptions. The commit also introduces `selectLinkedChapter` and validates
variant links against the bound manuscript.

Current native `structure_read(project,work)` chooses the primary prose document.
For a story-node search hit this integration deliberately uses the returned
`StructureView.documentId` and verifies it belongs to that work, instead of
pretending the currently selected manuscript owns the node. After D02 is fused,
pass the explicit selected/verified document ID into `structures.read`, retain
its returned document fence, and carry this through initial-data use. Review
`main.tsx`, `useWriter.ts`, `structure/structureApi.ts`,
`StructureWorkspace.tsx`, and the native structure read/edit/history/link paths
together. Do not resolve conflicts by dropping either the save/IME resolver gate
or D02's native document binding.

Sibling diagnostic integration uses the shared `storyLocation.ts` optional
`StoryInitialLocation` contract. Retain its appended `onNavigate` confirmation
argument, `writer.select(...,confirm?)` gate, and parent-dialog-before-child mount
fix. Search adds `navigateDocument` independently; Arc/Curve are untouched here.

## Validation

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

Strict Clippy on the combined base currently reports only a pre-existing
`clippy::collapsible_if` in `src-tauri/src/atlas/changes.rs:32`. No search warning
was emitted. This branch leaves that unrelated domain to the integration owner.
