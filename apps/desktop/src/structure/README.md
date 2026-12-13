# P0-06-STORY native workspace

The writing toolbar opens `StructureWorkspace` only after its independent prose
queue has flushed successfully. `useWriter` blocks native window closure while
the workspace is mounted. A node form protects edited input on Cancel/Escape;
scene drafts and pending submissions additionally block mode/level changes and
workspace closure. A failed request retains the input and the same command ID
for an unchanged retry.

## Native commands

- `structure_read({projectId,workId})`
- `structure_history({projectId,workId,id})` returns a read-only verified snapshot.
- `structure_edit({projectId,request:{workId,expectedRevision,commandId,action}})`

`host::structure` uses the same active-project identity and authorization guard
as prose commands. Every mutation uses one immediate SQLite transaction, checks
Work revision, appends an immutable Work snapshot and a command receipt, then
re-reads/verifies its complete result before committing. Prose document revision,
chapter order, placement IDs and body bytes are independent of the story tree.

Scene mutations use `action:{kind:'scene',sceneLevelId,change}`. `change.kind` is
`edit`, `addClue`, `resolveClue` or `reopenClue`; all carry `nodeId` and `revision`.
Resolve/reopen also carry `clueId`, `targetId` and `targetRevision`. The native
service checks the selected template level and both same-Work endpoint revisions.
Details are versioned `vss.scene.v1` node metadata; node notes, attributes and
unknown metadata survive edits. Status uses `story_nodes.status`.

Each clue retains a stable note ID. Resolved notes use D02 `foreshadows` edges
with `vss.scene_relation.v1` metadata. Notes sharing endpoints share one active
edge and retain separate `clueIds`. Reopening one note removes only its membership;
the last membership soft-terminates the edge. Node/relationship history is sealed
together. An archived payoff stays visible as archived and can be reopened.

## Integration prerequisites and limits

Migration 006 supplies Work template/revision/archive metadata. Migration 009
supplies typed node relationships. The coordinator owns registration, fingerprint,
backup/upgrade and bootstrap schema changes; this branch does not alter frozen
migrations or upgrade a project merely on opening it. Pre-009 reads keep the
scene board in structure-only mode. Independent prose remains writable without
a template or node.

Chapter navigation uses the verified DocumentItem locator, never node position or
body block identity. Chapter associations are edited through the structure form.
Character/event catalogs are not yet supplied by their native modules, so the
scene inspector disables those selectors and native writes reject nonempty IDs.
This prevents unchecked or invented cross-domain references.

Linux verification uses synthetic Chromium UI fixtures and real temporary SQLite
domain tests, without Tauri/Windows handle substitution. Actual Windows Tauri IPC,
NTFS handles, native close events and packaged-app restart remain Windows checks.

`VSS_STORY_BROWSER=/usr/bin/chromium node tests/story-workspace-flow.mjs` bundles
the real Studio and its frontend invoke adapters with a synthetic IPC responder.
It checks flush-before-open, node form Escape/IME guards, explicit discard
continuation without accidental submit, failed-request retry IDs, scene draft
closure/mode guards, reopen, and release of the simulated window-close guard.
`VSS_SCENE_BROWSER=/usr/bin/chromium node tests/scenes-flow.mjs` covers the board's
independent scene/clue interaction fixtures. Neither is a native IPC acceptance.
