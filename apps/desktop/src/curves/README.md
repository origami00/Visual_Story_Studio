# P1-05 / D08 story curves

`CurveWorkspace` is an independent modal; the integrating host supplies:

```tsx
<CurveWorkspace projectId={project.id} documentId={work.documentId}
  workId={work.id} onClose={close} onDirtyChange={protectPlanningDraft} />
```

`onOpenNode?(nodeId)` can provide a host-owned story-tree jump. The host must
respect `onDirtyChange(true)` when switching work, closing panes or handling native
window close requests, and flush independent prose before opening another editor.
This component does not modify the manuscript or take ownership from Document.

The scope is the frozen dictionary §9 and global architecture §12.4. The earlier
P1-05 roadmap names a future detailed design, but no separate approved five-level
specification exists in the accessible Space. No new logical baseline is claimed.
Five levels are template capability; actual direct-child nodes supply samples.
The service and tests also support more than five curve levels.

## Native interfaces and authority

- `read_curves({projectId,documentId,workId})`
- `mutate_curves({request:{projectId,documentId,workId,expectedRevision,
  expectedStructureRevision,commandId,action}})`
- `preview_curve_history({projectId,documentId,workId,id})`

Definitions belong to Project, optionally scoped to one Project template. A
series belongs to Work, a real parent node, and a same-Project definition. A point
has real composite foreign keys and must sample a direct child of that parent.
Writes serialize on Project `curve_revision` plus the Work's structure revision;
they also validate definition/series/point revisions and all native ownership.
`Command::commit_scoped` binds the real document session to the actual definition
or series target. Document supplies context, not curve ownership; another valid
document of the same Work can inspect the Work's historical snapshots.

Supported actions create/edit a definition, create a series, save authored points,
remove a point, and aggregate explicitly selected lower series. Every accepted
mutation stores an immutable, hashed D10 Work snapshot in the same transaction as
its receipt and primary operation. Historical views are read-only projections;
there is no operation that restores shared Project definitions from a Work view.

## Trust and authored values

Automatic `derived_value` and provenance remain separate from effective `value`.
Aggregation keeps existing manual/imported scores, weights, annotations, and locks;
it updates their automatic candidate. New derived points use the candidate as
their effective value. Manual editing is explicit and keeps prior candidate data.

The client supplies source series IDs, never an asserted aggregate result. Native
calculation requires complete direct-child source samples with the same metric.
Versioned provenance seals source series revision, definition revision, structure
revision, and a canonical input digest. Validation proceeds from deeper levels
upward without recursive traversal. Missing or transitively stale derived inputs
are rejected. Positive-weight averages are scaled to avoid finite-number overflow.
No missing value is filled with zero, and no curve segment bridges a missing or
stale point. Stats exclude stale values; overlay comparison is restricted to the
same parent and same definition, keeping units and narrative positions aligned.

An authored lock does not assert quality. Direction and key turning-point marks
describe the author's metric; the interface does not infer narrative merit.

## Cross-metric reading and historical recheck

“跨指标对读” opens a read-only comparison from the current parent. Authors can
choose up to four series of that same parent, including different definitions.
Each chart keeps its original scale; the shared cursor uses actual StoryNode IDs,
not titles, ordinal matching or normalized scores. Missing and stale derived
samples leave gaps. The current and historical axes each retain their own saved
ordering, with added/removed/archived slots explained separately.

The panel rereads `read_curves` and uses the existing sealed
`preview_curve_history` projection. Historical trust describes that snapshot,
not current source validity. The active document may be another valid manuscript
of the same Work: a snapshot's original Document ID does not become the active
writing context. No new host registration, DDL, snapshot fields or write command
is introduced.

Per-node comparison shows values, weights, locks, annotations, turning flags,
authored/imported/derived source and automatic candidate validity. Source revision,
definition revision and structure mismatches are explained only when visible in
the native projection; otherwise the native validation failure remains explicit.
The client never upgrades trust or recalculates an automatic value. A stale
candidate does not invalidate a manual effective value. Full saved numeric values
and point IDs/revisions remain available in each sample's details.

A numeric difference is shown only for the same series and node with two trusted
effective values and an identical definition and revision. Any definition revision
change suppresses subtraction, even if its numeric range happens to match. Values
of different metrics are never combined or ranked. “复核当前记录” explicitly refreshes
the read version. Before returning to current scoring/evidence the service is read
again; a revision change keeps the panel open for review. Missing historical-only
nodes cannot silently redirect to another sample. The existing mutation authority
handles all subsequent author edits, and the normal dirty/IME guard protects entry.
On a reread, an unavailable cursor ID remains selected and explained until the
author explicitly chooses another node or a historical source. Vanished series
are identified rather than replaced by equal names. Switching historical options
cannot expand the visible selection past the four-series view limit.

## Migration and validation boundary

015 is additive and depends on the approved Work/node scope. The coordinator owns
registration, fingerprints, app schema caps and backup/upgrade integration. No
opening path silently migrates an old project. Referenced samples prevent a node
being silently reparented; remove the sample explicitly first. Archived owners
must handle their live dependents before disappearing from the live projection.

Cloud checks use pinned dependencies and synthetic data only:

- `test-core curves::tests`: real temporary SQLite service, DDL, snapshots,
  conflict, replay, cross-Project/Work, stale provenance and rollback tests.
- `pnpm typecheck`, `pnpm test`, `pnpm build`.
- `VSS_CURVE_BROWSER=/usr/bin/chromium node tests/curves-flow.mjs`: real component
  and frontend invoke adapter with a synthetic IPC responder, including editing,
  same-key retry, IME/close guards, comparison, candidates, history and reopen.
- `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml curves::comparison_tests -- --test-threads=1`:
  real SQLite writers/history, separate units, stale candidates versus authored
  values, absent scores, unchanged manuscript and scope rejection.
- `pnpm --dir apps/desktop exec vitest run src/curves/comparison.test.ts src/curves/geometry.test.ts --maxWorkers=1 --no-file-parallelism`:
  ID joins, same-name nodes, scale/version fences, gaps and explicit trust reasons.
- `CHROMIUM_PATH=/usr/bin/chromium node apps/desktop/tests/studio-curve-comparison.mjs`:
  independent real Rust/SQLite transport, multi-metric and historical reading,
  precise scoring/evidence return, external-write refusal, definition change,
  dirty/IME guards and actual SQLite reopen in a secondary manuscript; real D02
  source archive with a same-name sibling, retained unavailable cursor, historical
  value review and explicit selection of the new current sibling.

The browser responder is not native Tauri. Windows IPC, NTFS folder handles,
packaged restart, installation and actual OS close events require Windows checks.

2026-12-13 comparison validation: 2 new real SQLite tests passed (the isolated
transport is ignored in the default unit run); 16 comparison/geometry Vitest tests
passed with one worker. Real Chromium + Rust/SQLite schema 28 passed four groups,
35 UI requests, including exact keyboard focus, a second manuscript and an actual
D02 source archive with an active same-name sibling. Offline frozen installation,
TypeScript, Vite build and Linux `cargo clippy --tests -- -D warnings` passed.
The final browser run reused the freshly compiled isolated Rust test service.
No full product suite, Windows native IPC or physical IME validation was claimed.
