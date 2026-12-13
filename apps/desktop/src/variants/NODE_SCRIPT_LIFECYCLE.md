# Node screenplay manager

Status: review / validation. Entry: **文稿 → 正文变体 → 节点剧本管理**. The manager is a separate, read-only catalog plus explicit archive/restore actions; it edits no author text.

`VariantStudio` uses its existing unsaved/IME/recovery barrier before entering the manager and releases the clean source-variant draft lease. Returning creates a fresh session from the native catalog. State changes refresh both the variant catalog and the Studio project snapshot so archived scripts leave the active document menu. Project/Work scope is fixed for the mounted manager.

Each request freezes Document, owned ScriptVariant and Node IDs plus all three expected revisions and one command ID. Only a validated receipt can clear that request. A lost reply keeps the original request for explicit retry; cancellation or window close cannot discard it silently. An explicit “保留磁盘状态并返回” action leaves disk state intact and requires a fresh catalog when reopening. A successful retry can complete a previously requested window close. The original receipt and current native catalog can describe different lifecycle moments and are displayed accordingly.

The manager shows why an archived script cannot yet be restored (archived owner Node or changed template), and why available recovery drafts must be handled first. Native validation remains authoritative. It never silently restores a Node or discards drafts. The service contract and SQLite coverage are documented in `src-tauri/src/screenplay/node/lifecycle/README.md`.

## Reproducible validation

Run from `apps/desktop`, after sourcing `/workspace/.vss-tools/vss-env.sh`:

- `pnpm run typecheck`: passed.
- `pnpm test -- --run`: 439 passed across 64 files.
- `pnpm run build`: passed.
- `CHROMIUM_PATH=/usr/bin/chromium node tests/studio-node-script-lifecycle.mjs`: all three groups passed, schema 22, 71 native requests.

The standalone Chromium script uses the real Rust SQLite producer and real Studio components. It creates synthetic prose, a saved novel variant and an independently edited node script, then exercises archive, explicit D02 Node archive/restore prerequisites, original script/history/novel preservation, database reopen and a reply deliberately lost after a native commit. It uses no SQL lifecycle fixture. Synthetic window-close and browser composition barriers do not establish Windows/Tauri close events, physical IME, NTFS or packaged application validation.
