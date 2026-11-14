# Foundation Task Board

**Baseline:** WebCoding Foundation V1.0  
**Branch:** foundation/bootstrap  
**Status:** In progress  
**Policy:** No Docker. Windows-native first. Do not begin business feature development until Foundation exit criteria are met.

## Work packages

| ID | Task | Owner | Reviewer | Dependencies | Status | Acceptance evidence |
|---|---|---|---|---|---|---|
| FND-001 | Remote repository audit | A02 | G01 | — | accepted | FOUNDATION_REPOSITORY_AUDIT.md |
| FND-002 | Establish agent-wide instructions | A01 | G01 | FND-001 | review | AGENTS.md |
| FND-003 | Register 30 roles | A01/H01 | G01 | FND-002 | review | AGENT_ROSTER.md; 30 unique IDs |
| FND-004 | Validate candidate model IDs and availability | A01 | G01 | FND-003 | ready | MODEL_VALIDATION_MATRIX.md |
| FND-005 | Audit local Windows toolchain | E03 | F03 | FND-001 | validation | Git/Codex/Node/pnpm and standalone Rust MSVC compile-link-run verified; WebView2 and Tauri-specific checks pending |
| FND-006 | Validate Codex cloud repository access | A01 | A02 | FND-001 | ready | CLOUD_CODEX_SMOKE_TEST.md |
| FND-007 | Define Git branch and PR governance | F01 | G01 | FND-001 | ready | GIT_WORKFLOW.md |
| FND-008 | Add baseline no-Docker CI | F01 | G05 | FND-002, FND-003 | validation | User reports local validator exit code 0; GitHub Actions run/status still unverified |
| FND-009 | Define local environment isolation | F02/E02 | G01 | FND-005 | ready | ENVIRONMENT_ISOLATION.md |
| FND-010 | Multi-agent parallel pilot | A01 | G01/G05 | FND-004, FND-006, FND-007, FND-008 | blocked | pilot report |
| FND-011 | Foundation acceptance | A01 | G05 + human owner | FND-001..010 | blocked | signed acceptance report |

## Latest execution update — 2026-11-15\n\n- User confirmed the existing local repository at `F:\\Visual_Story_Studio` is already connected to Codex locally and configured for cloud repository access. Do not reclone or repeat connection setup.\n- Local Git status: `foundation/bootstrap`, tracking `origin/foundation/bootstrap`, clean working tree. Latest user-reported commit at that time: `dd5b265`.\n- Local tool results: Git 2.48.1.windows.1; Codex 0.169.0-alpha.11.1; Node v22.19.0; pnpm 11.7.0. `rustc` and `cargo` were not found in that terminal; installation versus PATH is unresolved.\n- First Foundation script failure was a false negative caused by requiring the English literal `No Docker` while the baseline correctly uses Chinese wording. Script updated to recognize Chinese or English policy wording. Corrected script has not yet been executed locally.\n- Windows environment audit document updated with these observations and safe Rust diagnostics.\n\n## Latest execution update — user-reported local verification\n\n- Local Foundation validator exited 0: 8 required files, 30 unique role IDs, Windows-native and no-Docker policy all passed.\n- Local repository remains on `foundation/bootstrap`, tracks `origin/foundation/bootstrap`, and working tree is clean at `2921b63`.\n- Git 2.48.1.windows.1, Codex 0.169.0-alpha.11.1, Node v22.19.0 and pnpm 11.7.0 are available.\n- Official Rustup stable MSVC minimal toolchain installed: rustup 1.29.3, rustc 1.100.0, cargo 1.100.0. A temporary `x86_64-pc-windows-msvc` program compiled, linked and ran successfully. User PATH now includes `C:\\Users\\Lenovo\\.cargo\\bin`; restart Codex if its existing process has stale PATH.\n- This proves the standalone Rust toolchain, not a Tauri application build. WebView2 and Tauri-specific prerequisites remain to be checked.\n- The corrected local Foundation validator passed; GitHub Actions execution remains unverified.\n\n## Immediate next execution order

1. Run FND-008 baseline CI on a Windows-hosted runner.
2. Complete FND-004 model validation from the actual Codex model selector and representative tasks.
3. Complete FND-005 local Windows audit using the supplied PowerShell script.
4. Verify FND-006 cloud Codex can clone, read, edit a task branch, run checks, and submit a PR.
5. Finish FND-007 and FND-009, then run FND-010.

## Definition of done

A task is done only when:
- its deliverables exist on a branch;
- required commands were actually executed;
- an independent reviewer checked the result;
- evidence is linked in the task record;
- no unapproved architecture change was introduced.

Never mark an item complete based only on a generated plan or configuration file.
