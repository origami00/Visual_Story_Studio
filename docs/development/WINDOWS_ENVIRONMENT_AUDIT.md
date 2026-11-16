# Windows Local Environment Audit

**FND-005 subsequent evidence:** [Native validation entry](FND005_NATIVE_VALIDATION.md) and [round report](reports/2026-11-15-fnd005-development-report.md) supersede pending default-debug/Tauri statements below. Process initialization, unchanged default debug with PDB, isolated Tauri debug build, rendered IPC reply and normal exit are verified; task review. Historical linker cause and startup latency remain uncertain. No Release/installer acceptance is implied.

**2026-11-15 current revalidation:** See [native Windows revalidation](audits/2026-11-15-windows-revalidation.md). WebView2/MSVC/SDK are now observed; inherited Rust PATH and default debug linking remain unresolved. FND-005 remains validation. The older user-reported snapshot below is retained as history.

**Status:** Core CLI and Rust MSVC compiler/linker smoke test passed; desktop prerequisites still pending  
**Target:** Windows x64, native toolchain, no Docker.  
**Latest user-reported verification:** 2026-11-15.

## 1. Verified local results

| Tool | Detected version/result | Status | Evidence |
|---|---|---|---|
| Git | 2.48.1.windows.1 | passed | User-reported PowerShell output |
| Codex | 0.169.0-alpha.11.1 | passed | User-reported PowerShell output |
| Node.js | v22.19.0 | passed | User-reported PowerShell output |
| pnpm | 11.7.0 | passed | User-reported PowerShell output |
| rustup | 1.29.3 | passed | Official Rustup stable MSVC installation |
| rustc | 1.100.0 | passed | User-reported compiler version |
| cargo | 1.100.0 | passed | User-reported Cargo version |
| Rust target | x86_64-pc-windows-msvc | passed | Explicit target compile/link/run smoke test passed |
| Rust installation profile | minimal, stable-x86_64-pc-windows-msvc | passed | User-reported installation |
| Rust PATH | C:\Users\Lenovo\.cargo\bin | configured | Added to user PATH; current PowerShell session temporarily loaded it |
| MSVC Build Tools | compiler/linker usable for Rust smoke test | partially verified | Rust compile, link and execution passed; full Tauri prerequisites still need review |
| WebView2 Runtime | not reported | pending | Verify before Tauri desktop initialization |
| Tauri CLI | not reported | pending | Tauri project not initialized yet |

## 2. Git and repository baseline

- Local repository: `F:\Visual_Story_Studio`
- Branch: `foundation/bootstrap`
- Upstream: `origin/foundation/bootstrap`
- Working tree: clean
- User-reported local branch fast-forwarded to commit `2921b63` and matches the remote tracking branch.
- Existing local repository and Codex local/cloud repository configuration are already established. Do not reclone or repeat repository connection setup.

## 3. Foundation validator

The first run failed because the validator required the literal English phrase `No Docker`, while the baseline correctly expressed the policy in Chinese as `无 Docker 政策`.

The validator was corrected to recognize Chinese or English wording. User subsequently reports:
- exit code 0;
- all 8 required files passed;
- 30 unique agent IDs passed;
- Windows-native and no-Docker policy passed.

This is accepted as a user-reported local execution result. GitHub Actions execution is a separate check and remains unverified.

## 4. Rust toolchain diagnosis and resolution

The earlier terminal could not resolve `rustc` and `cargo`. The user installed the official Rustup stable MSVC toolchain using the minimal profile.

Observed:
- rustup 1.29.3
- rustc 1.100.0
- cargo 1.100.0
- target x86_64-pc-windows-msvc
- a temporary Rust program compiled, linked, and ran successfully.

The user added `C:\Users\Lenovo\.cargo\bin` to the user PATH and temporarily loaded it in the validation PowerShell session. If an already-running Codex terminal still cannot find Cargo, restart Codex to inherit the updated PATH.

Official installation reference: https://rust-lang.org/tools/install/

## 5. Remaining checks before Tauri engineering is considered ready

1. Open a fresh PowerShell and Codex terminal; confirm `rustc --version`, `cargo --version`, and `rustup show` work without manually modifying PATH in-session.
2. Verify the installed MSVC C++ Build Tools workload and Windows SDK against the selected Tauri version.
3. Verify WebView2 Runtime.
4. After the Tauri project is initialized, run a real Tauri build and desktop launch smoke test.
5. Pin Rust toolchain and package-manager versions after compatibility review.

## 6. Safety

- Do not install Docker or WSL as a prerequisite.
- Do not run commands against real creative project databases.
- Do not silently alter system PATH or install software.
- SQLite CLI is optional.
- Do not claim Tauri desktop compilation has passed based only on a standalone Rust program.

## 7. Current conclusion

The Windows-native Rust compiler/linker path is operational. The earlier missing-command issue has been resolved in the tested PowerShell session. Full desktop toolchain readiness remains pending WebView2 and Tauri-specific validation.
