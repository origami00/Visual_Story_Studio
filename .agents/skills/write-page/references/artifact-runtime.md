# Edit a workbook, presentation or canvas with the Pages connector

1. Use the same Page ID throughout. Read a workbook or presentation with `inspect_artifact`. For a canvas, follow the steps below. An attachment alone doesn’t authorize an edit.
2. For requested changes, call `execute_artifact_code`. Use a fresh async callback for each batch. The callback receives `session` and the existing `workbook`, `presentation` or `whiteboard`. Keep the document and its object IDs.
3. When using `inspect()` inside the callback, await or return the promise from `workbook.inspect(...)` or `presentation.inspect(...)`. Await it before continuing an edit. You can return the promise if inspection is the callback’s final operation. To send back JSONPath records, use `return (await workbook.inspect(options)).records` or `return presentation.inspect(options).then(report => report.records)`.
4. Only `committed` confirms the save. If the result is `accepted` or unknown, call `get_artifact_execution_status` with the original Page ID and idempotency key before editing again. Verify the saved content before reporting success.

If a required tool is unavailable or you can’t confirm a save, stop and explain.

## Canvas edits

Follow the Canvas skill when available. If you need to interpret content that’s missing from the snapshot, read it with `inspect_artifact` first. Choose the target by meaning before writing code. Don’t guess from keywords. If the target is ambiguous, ask.

When you have enough information, use one edit callback. Find existing objects by ID in `whiteboard.elements.items`. If the target is gone or the content you relied on has changed, stop without editing. Use current properties, change only what the user requested and return the result. To add a shape, use `whiteboard.shapes.add`.

## Files in cloud callbacks

Cloud artifact callbacks share files and installed dependencies with the task's shell/code tools, but not process globals. Desktop-only files are unavailable.

Use absolute paths with Node `fs`, `child_process` for installed binaries, and file URLs for imports: `await import("file:///mnt/data/helper.mjs")`. Check `process.cwd()` for the working directory. Rename rewritten modules to avoid Node's import cache; file reads see current contents. For workspace packages, use `createRequire()` rooted in that workspace.

## Images in execute_artifact_code

Render slides with `presentation.render()` inside the callback.

For direct pixel reads, set `hydrate_images: true` and pass the needed
`library-file:` URIs in `image_references`.

When adding or replacing an image in the `code` callback passed to `execute_artifact_code` for a presentation or spreadsheet Page, reuse an existing authorized `library-file:` image reference, or call `upload_artifact_images` to obtain one. The `paths` parameter of `upload_artifact_images` must point to PNG, JPEG, GIF or WebP files that already exist in the task workspace container, using absolute paths such as `/mnt/data/photo.png`, rather than `file://` URLs or paths on the user's computer. Prefer batches of at most four images; the tool accepts at most 16 paths, 10 MiB per image and 16 MiB total per call. Resize or recompress oversized images before uploading.

Pass each reference in the `image_references` parameter of that `execute_artifact_code` call and use the same reference as the image object's `path` inside its `code` callback. In these callbacks, do not embed bytes, blobs, base64 or `dataUrl` values in image objects or set their `path` to a task file path. Keep successful references from a partial upload. An `unknown` upload may already have persisted: check the Page's attachments before attempting it again; `get_artifact_execution_status` resolves edits, not uploads. Follow the corresponding presentation or spreadsheet skill for native artifact authoring.

## Newly installed fonts in the Pages connector

If exposed, `font_files_to_load` accepts absolute `.ttf`/`.otf` file paths, not directories or globs. Fonts affect rendering/measurement, are not embedded, and cannot replace loaded application faces.

Omit while rendering works. If it stops, pass paths again; reinstall missing files first. Unchanged files are deduplicated.

Font loading is best effort: check edit `status` separately from `font_loading`. Repair fonts through `inspect_artifact`, never by replaying a saved/accepted edit. Resolve unknown edits with `get_artifact_execution_status`.

- `disabled` / `runtime_unsupported`: use available fonts; report incompatibility if needed.
- `memory_limit`: use loaded fonts; avoid repeated registration attempts.
- `registration_failed`: follow `error_details`; fix paths/permissions, replace invalid files, use loaded faces for collisions, or fewer/smaller files for budget errors. A failed batch may have loaded earlier files.
