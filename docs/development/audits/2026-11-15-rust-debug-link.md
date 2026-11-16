# Rust debug link investigation — 2026-11-15

Task FND-005-LINK; E03; review. Baseline 8d485ea, branch codex/fnd005-linker.

Before compiling an isolated Cargo fixture: audit authorizes a dependency-free synthetic Rust 2021 binary using installed rustc/cargo 1.100.0, x86_64-pc-windows-msvc. No package downloads, framework scaffolding, application data or repository Cargo manifest. Each fixture is a unique OS temporary directory. Default Cargo dev profile retains debuginfo. This audit does not select product dependencies.

Initial no-flags rustc baseline succeeded (3.097 seconds, exit 0), generated smoke.pdb and printed VSS_FND005_RUST_SMOKE_OK (exit 0). Previous 65-second linker wait has not yet reproduced; do not claim a root cause or apply speculative flags. Runtime was separately observed to finish after a noticeable first-launch delay; initial harness did not time runtime.

Ranked hypotheses before differential tests: (1) transient PDB service wait predicts successful unchanged repeats; (2) first-run executable inspection predicts runtime delay distinct from link time; (3) temporary-directory effects predict changing only temp root changes result; (4) toolset problem predicts changing only installed linker changes reliability. Test unchanged repetitions first.

## Completed observations

Status: review (independent review/validation pending). No linker fix was applied: the earlier wait is not reproducible in this session. No stripping, debuginfo reduction, `/DEBUG:FULL`, `/INCREMENTAL:NO`, toolset switch, global PATH mutation, VS install/repair or shared PDB service termination is needed for the passing checks. Calling this a diagnosed PDB service defect would exceed the evidence.

Installed versions actually queried: rustc 1.100.0 (`0ef1bc386`, 2026-11-09), LLVM 23.1.5; cargo 1.100.0 (`3acc79c0c`, 2026-11-05). A separate `rustc --print link-args --target x86_64-pc-windows-msvc smoke.rs -o probe.exe` diagnostic completed exit 0 and confirmed the actual linker remains `E:\visualstudio\visualstudio2022\Community\VC\Tools\MSVC\14.43.34808\bin\HostX64\x64\link.exe`, file version 14.43.34808.0. Its unmodified arguments include `/DEBUG` and `/PDBALTPATH:%_PDB%`. The installed VS2026 link.exe exists under 14.50.35717, but was not selected or tested.

Commands below ran in the assigned worktree; each script call prints its exact unique output root and writes result.json, stdout.log, stderr.log and run-stderr.log there. Success requires compiler exit 0, nonempty PDB, executable exit 0 and the exact marker. PDB existence alone cannot establish full source-level symbols; the Cargo verbose diagnostic independently confirms `-C debuginfo=2` and `dev [unoptimized + debuginfo]`.

| Actual invocation | Compile seconds / exit | Run seconds / exit | Artifact root |
|---|---:|---:|---|
| `pwsh -NoProfile -File scripts/toolchain/Test-RustDebugLink.ps1 -TimeoutSeconds 120` | 3.097 / 0 | not timed / 0 | `%TEMP%\vss-rust-debug-ee7f42bb5cd74d01a5921feab7c22bcc` |
| `pwsh -NoProfile -File scripts/toolchain/Test-RustDebugLink.ps1 -TimeoutSeconds 180` | 1.418 / 0 | 40.856 / 0 | `%TEMP%\vss-rust-debug-690ca28b496b46b38cf3ab2157745e81` |
| `pwsh -NoProfile -File scripts/toolchain/Test-RustDebugLink.ps1 -Cargo -TimeoutSeconds 180` | 1.539 / 0 | 30.824 / 0 | `%TEMP%\vss-rust-debug-0922221a4e0c4b6f99922c5b2e39110d` |
| `pwsh -NoProfile -File scripts/toolchain/Test-RustDebugLink.ps1 -Cargo -TemporaryRoot F:/VSS-Worktrees -TimeoutSeconds 180` | 1.384 / 0 | 1.079 / 0 | `F:\VSS-Worktrees\vss-rust-debug-c07c747b18784862bc9ff5d95b97b3bb` |
| From that F: fixture: absolute cargo path, `build --offline --target x86_64-pc-windows-msvc -vv --target-dir verify-target` | Cargo reports 1.06 / 0 | not run | same root; `cargo-verbose.log` and `verify-target` |
| `& ./scripts/toolchain/Test-RustDebugLink.ps1 -TemporaryRoot F:/VSS-Worktrees -ExtraRustcArguments @('-C','vss-invalid-negative-control=yes')` | 0.191 / 1 | correctly not run | `F:\VSS-Worktrees\vss-rust-debug-32a61957d92c458bb158f6219fba9dde` |

The negative control emitted `passed: false`, returned script exit 1 and had no PDB. It verifies compiler failures are not masked; it does not reproduce the historical linker hang. A separate diagnostic `strip=debuginfo` call still produced a PDB on this toolchain and passed the artifact check; it is explicitly excluded from debug acceptance evidence and demonstrates why the full Cargo compiler command is recorded. It was not adopted as a workaround. That diagnostic is under `F:\VSS-Worktrees\vss-rust-debug-626ca6da644849a18668af30a8f2ddd3`.

`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `RUSTC_WRAPPER`, `RUSTC_WORKSPACE_WRAPPER`, `CARGO_PROFILE_DEV_DEBUG`, and `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER` were all unset in the tested process. Test script uses absolute Rust tool paths and does not address parent-session PATH refresh.

The F: vs C: runtime difference supports tracking startup separately, but is not a controlled proof of antivirus, SmartScreen or filesystem causation. No security protection was disabled. The historical default linker failure remains unexplained; current default debug readiness is supported by repeated successful builds. Exact old live process/PDB-service state is unavailable. Consequently toolset/PDB endpoint experiments were not justified after unchanged defaults passed.

## Harness boundaries and handoff

The harness requires PowerShell 7, uses ProcessStartInfo with no visible window and asynchronous stdout/stderr capture, and gives compilation 180 seconds by default plus a separate 60-second executable deadline. It records CPU/path samples for descendants discoverable while a build remains running. Successful short builds produced no sampled linker/PDB descendants; actual linker identity above comes from the explicit print-link-args probe, not invented process observations. On timeout it kills only rustc/cargo/link processes whose IDs and creation timestamps belong to the launched tree; it never terminates mspdbsrv. Timeout yields failure, not a natural linker error diagnosis. Artifacts remain in unique synthetic directories for review; they are not committed or production data.

If a future linker run is CPU-progressing near the default deadline, the operator can request up to 900 seconds with `-TimeoutSeconds`. No permanent environment or application settings are changed. The optional diagnostic arguments/environment are labeled `diagnostic_overrides` in JSON; use no overrides for default acceptance. Cargo mode records verbose compiler output for debugging-symbol verification.

Tauri build/launch may proceed in the separately audited isolated spike. Tauri, SQLite recovery, packaging and UI validation are outside this task and have not been claimed here. No new automated mock test was added: the actual compiler/PDB/executable feedback loop is the relevant seam. Current checks establish successful default compilation, not permanent resolution of the historical transient condition.

Changed paths: this audit and `scripts/toolchain/Test-RustDebugLink.ps1`. Commit reference is the Git commit introducing this audit (reported in handoff); no push or PR by this agent. Follow-up: independent review, repeat final harness, and attach Tauri spike evidence before FND-005 acceptance.

Final verbose harness check (06:39:55Z): `pwsh -NoProfile -File scripts/toolchain/Test-RustDebugLink.ps1 -Cargo -TemporaryRoot F:/VSS-Worktrees -TimeoutSeconds 180` returned exit 0, `diagnostic_overrides: false`, compile 2.447 s, run 40.226 s, PDB and marker present. Artifacts: `F:\VSS-Worktrees\vss-rust-debug-9e795657553b4910aaf46012d240bc70`. This later slow F: launch rules out claiming the drive change alone cures startup delay. PowerShell parser check and `git diff --check` passed; timeout termination branch was not forced against a real hung linker because the reported wait did not reproduce.

After adding parent PID/start-time revalidation and bounded output-pipe draining, the same final Cargo harness command passed again: compile 1.880 s, run 40.693 s, compiler/program exit 0, PDB present, no diagnostic overrides. Root: `F:\VSS-Worktrees\vss-rust-debug-eb2180e065f645319ec272678bbfb36f` (06:40:58Z). This is the final-script execution evidence.
