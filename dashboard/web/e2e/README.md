# Native runtime browser validation

Run serially on Windows after building the integrated Rust test executable and production web assets. No package or browser installation is performed by this runner.

From the repository root in PowerShell, set `VSS_FIXTURE_EXE` to the prebuilt dashboard libtest executable, `VSS_DASHBOARD_FIXTURE_DIST` to the integrated production `dist` directory, and optionally `VSS_PLAYWRIGHT_ROOT` to an existing package directory containing installed Playwright. Then run `node dashboard/web/e2e/runtime-browser.mjs`.

`VSS_EDGE_PATH` optionally overrides the installed native Edge executable. Without `VSS_FIXTURE_EXE`, the controller invokes the opt-in ignored Cargo fixture test. `VSS_DASHBOARD_FIXTURE_EMPTY=1` runs the registered empty synthetic project. `VSS_BROWSER_SCREENSHOT` is an explicit opt-in absolute PNG output path; capture occurs only after pairing is complete and populated synthetic data is shown. Keep screenshots and command receipts outside Git.

The fixture creates fresh temporary SQLite and runs the actual Rust Runtime/API. Its private stdin approves the public pairing code and submits a native synthetic task event. Child stdout/stderr are consumed without forwarding bindings, codes, tokens, or paths. Normal fixture shutdown must exit zero; each wait is bounded and failure cleanup closes Edge and the fixture.

Normal pairing, snapshots and event delivery use the real service. Failure checks explicitly intercept only stream responses for 410/401/403 and abort one actual IndexedDB write transaction. These injected conditions demonstrate browser recovery, not proof that the server naturally emitted those errors. Offline mode is Playwright transport emulation. Zoom uses Chromium CSS zoom at 200%; this checks layout overflow but does not establish screen-reader or full accessibility compliance.

Every printed PASS corresponds to a completed assertion. The runner source and syntax validation alone are not a browser result. Review the actual command exit status, including clean Rust shutdown, and retain a receipt for the tested candidate. Current checks do not replace server authorization tests, sustained performance measurements, or production deployment validation.

For DDP-05-ROUND, set `VSS_DASHBOARD_FIXTURE_GIT` to the absolute installed Git for Windows executable and run the populated fixture. It registers a temporary Git worktree and inbox, and imports two receipts through a separate database connection while the existing SSE stream stays open. The browser checks a successful test notification and a project evidence update with unknown test coverage. The fixture verifies both event types against SQLite, checks that the snapshot watermark advances, and inspects the public evidence fields after each import. The original populated and empty modes run with this variable unset.

For DDP-06-ROUND, set `VSS_DASHBOARD_FIXTURE_GITHUB=1` with the populated fixture. The test injects synthetic GitHub GET responses into the native collector while a paired Edge session is already reading the project. It checks a successful same-head observation, an independent 429 response, project filtering on both read endpoints, and expiration of the displayed CI before the deferred next request. The browser clock advances across the observation deadline while the existing SSE stream stays open.
