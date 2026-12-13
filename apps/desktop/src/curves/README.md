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

The browser responder is not native Tauri. Windows IPC, NTFS folder handles,
packaged restart, installation and actual OS close events require Windows checks.
