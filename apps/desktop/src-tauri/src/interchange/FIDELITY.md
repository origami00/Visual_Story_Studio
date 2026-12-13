# Native exchange fidelity preflight

Status: review / validation. Based on `9281778`. This extends the existing FDX/Fountain exchange and frozen D03 ownership model; it creates no new storage authority, dependency or host command.

The native renderer reads back the **complete final output bytes** before granting an export preview. The report binds to their SHA-256, the same digest stored by `ExchangeSelections` and checked again by `Rendered::into_bytes`. A preview sample is only a prefix for display; it is not the comparison input. Publishing still reads the same saved Document/Work/revision, refuses available recovery drafts and uses the existing create-new writer. A changed source or digest cannot publish different bytes under the old preview.

The projection compares ordered display text, paragraph kind, scene number, effective displayed speaker and delivery cue. An implicit cue speaker and its explicit imported name are equivalent. Names are text, never identity. Paragraph merges/splits are reported by position with both paragraph totals; no unbounded sequence-alignment algorithm is introduced. Full text is compared, then up to 12 examples of 240 Unicode scalar values are shown around the first differing character. Unavailable bounded reads have a distinct status and never claim fidelity.

`matched` means only these saved-script display/paragraph fields matched this reader. It does not promise preservation of original external layout, font runs, revision markup, project IDs, ownership, permissions, provenance, dialogue classifications or every native scene-field partition. Existing format warnings remain visible. FDX XML numeric references protect native CR and significant attribute TAB/LF/CR from XML normalization. Fountain normalization remains explicit rather than being relabeled lossless.

Imported character names remain display text. External FDX metadata, even carrying a real local character ID and matching name, cannot acquire a binding or a CharacterWorkLink. Explicit local binding remains a separate native action. Export does not emit local character IDs; reimport does not inherit their permissions. Import preview now states this boundary when character text is present.

## Contract

`ExportPreview` adds `fidelity`:

- `status`: `matched | differences | unavailable`.
- `outputSha256`: digest of the full final UTF-8 output, equal to `sourceSha256` on the preview.
- `sourceParagraphs`, nullable `returnedParagraphs`, `changedParagraphs`, `truncated`.
- `examples`: ordered `paragraph` (1-based comparison position), changed `fields`, nullable `before`/`after` samples with kind, display text, omission flags, scene number, speaker and delivery.

The TS adapter checks digest equality, counts, status consistency and bounded example shapes before accepting the grant. A malformed report releases the new grant and leaves no publish control for it. No publish request or shared entry-point change is needed.

## Focused verification

- `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml interchange -- --test-threads=1`: 11 passed (7 new), including XML whitespace/Unicode, late changes beyond the preview, grouping differences, bounded reader refusal, exact byte/report digest binding, real SQLite same-name/ID import isolation and explicit local binding/export/reimport isolation.
- `cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --tests -- -D warnings`: passed.
- `pnpm --dir apps/desktop exec vitest run src/interchange/fidelity.test.ts --maxWorkers=1 --no-file-parallelism`: 13 passed.
- `pnpm --dir apps/desktop run typecheck`: passed.

`CHROMIUM_PATH=/usr/bin/chromium RUST_TEST_THREADS=1 node apps/desktop/tests/studio-interchange-fidelity.mjs`: all three groups passed, schema 27, 27 browser-driven native requests plus direct native setup/readback/negative checks. It reads only newly created synthetic export files to verify full bytes against both preview and fidelity digests, checks create-new refusal, malformed audit rejection and stale-source refusal, then reopens SQLite to check original content and imported character-binding isolation.

`pnpm --dir apps/desktop run build` passed. Vite reported a 507.25 kB main chunk against its 500 kB warning threshold; no shared entry point, split policy or threshold was changed. No full test suite or packaged Windows/Tauri/NTFS/physical IME result is implied.
