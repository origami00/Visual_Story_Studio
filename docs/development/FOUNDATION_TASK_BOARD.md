# Foundation Task Board

**Baseline:** WebCoding Foundation V1.0  
**Branch:** foundation/bootstrap  
**Status:** in_progress
**Policy:** No Docker. Windows-native first. Do not begin business feature development until Foundation exit criteria are met.

## Work packages

| ID | Task | Owner | Reviewer | Dependencies | Status | Acceptance evidence |
|---|---|---|---|---|---|---|
| FND-001 | Remote repository audit | A02 | G01 | — | accepted | FOUNDATION_REPOSITORY_AUDIT.md |
| FND-002 | Establish agent-wide instructions | A01 | G01 | FND-001 | review | AGENTS.md |
| FND-003 | Register 30 roles | A01/H01 | G01 | FND-002 | review | AGENT_ROSTER.md; 30 unique IDs |
| FND-003-DEPLOY | Deploy project Codex Agent definitions | A01 | G01 | FND-003 roster, FND-004 allocation | review | [Deployment status](AGENT_DEPLOYMENT_STATUS.md); 30 roles recognized locally, representative sessions, permission probe and review evidence |
| FND-004 | Validate candidate model IDs, availability and initial role allocation | A01 | G01 | FND-003 | accepted | User confirms all four desktop models/all tiers; T01 and T02 reviewed; four-model role allocation adopted in AGENT_ROSTER.md V1.0; no further model benchmark planned |
| FND-005 | Audit local Windows toolchain | E03 | F03 | FND-001 | review | Process PATH + default debug/PDB + pinned compatibility + local Tauri debug UI/IPC/normal exit + Windows CI verified; see reports/2026-11-15-fnd005-development-report.md; Release/packaging untested |
| FND-006 | Validate the Codex Cloud to Windows handoff | A01 | A02 | FND-001 | review | PR #5 and #6 retain successful CI on the reviewed heads. The nominated non-author collaborator accepted the invitation and has write access. Review requests are pending on both PRs. [Review handoff](reports/2026-11-15-fnd006-007-review-followup.md) |
| FND-007 | Verify Git branch and PR governance | F01 | G01 | FND-001 | validation | [G01 reviewed the active rules and blocking evidence](reviews/2026-11-15-fnd007-g01-review.md). The nominated reviewer has been requested on draft PR #1. Read back approval and CI after an eligible approval on the same head. |
| FND-008 | Add baseline no-Docker CI | F01 | G05 | FND-002, FND-003 | accepted | User verified push run #14 and PR run #15 on windows-latest both successful |
| FND-009 | Validate the three Windows environment boundaries | F02 | G01 | FND-005 | review | [Environment isolation](ENVIRONMENT_ISOLATION.md) and [native test evidence](reports/2026-11-15-fnd009-development-report.md), Draft PR #7 |
| FND-010 | Multi-agent parallel pilot | A01 | G05 | FND-004, FND-006, FND-007, FND-008 | blocked | [H01 and F01 task packets](FND010_PILOT_PLAN.md) checked. Dispatch follows formal FND-006 review and completion of FND-007 validation |
| FND-011 | Foundation acceptance | A01 | G05 + human owner | FND-001..010 | blocked | signed acceptance report |

## Verified execution facts — 2026-11-15

当前状态见[统一任务板](../../DEVELOPMENT_TASK_BOARD.md)和 [FND-003-DEPLOY 报告](reports/2026-11-15-fnd003-development-report.md)。FND-004 保持 accepted，FND-007 为 validation，FND-005 与 FND-003-DEPLOY 为 review。内部独立复核不等于 FND-010/011 验收。下方为早期 Foundation 交付快照。

- Existing local repository: `F:\Visual_Story_Studio`. It is already connected to Codex locally and configured for cloud repository access. Do not reclone or repeat repository connection setup.
- Local branch: `foundation/bootstrap`; upstream: `origin/foundation/bootstrap`; working tree clean. User reports local branch fast-forwarded to `2921b63` and matches the remote tracking branch at that point.
- Git 2.48.1.windows.1; Codex 0.169.0-alpha.11.1; Node v22.19.0; pnpm 11.7.0.
- Official Rustup stable MSVC minimal toolchain installed: rustup 1.29.3, rustc 1.100.0, cargo 1.100.0. A temporary `x86_64-pc-windows-msvc` program compiled, linked and ran successfully.
- User PATH includes `C:\Users\Lenovo\.cargo\bin`; restart Codex if its existing process has stale PATH.
- Local Foundation validator exited 0: 8 required files, 30 unique role IDs, Windows-native and no-Docker policy passed.
- Initial validator failure was a false negative: script required literal English `No Docker` while the baseline used Chinese `无 Docker 政策`. The script was corrected to recognize Chinese or English policy wording.
- Standalone Rust toolchain validation does not prove a Tauri application build. WebView2 and Tauri-specific prerequisites remain pending.
- GitHub Actions `Foundation Windows Validation` passed twice on `windows-latest` for commit `5b41780`: push run [43636964518](https://github.com/origami00/Visual_Story_Studio/actions/runs/43636964518) and pull-request run [43636969747](https://github.com/origami00/Visual_Story_Studio/actions/runs/43636969747). User verified both `Validate Foundation baseline` steps succeeded. FND-008 accepted.
- The Foundation PR remains a draft and has not been merged into `main`.

## Model validation update — 2026-11-15\n\n- Public OpenAI documentation confirms candidate IDs: `gpt-6-astra`, `gpt-6.1-sol`, `gpt-6.1-terra`, and `gpt-6-luna`.\n- Publicly documented reasoning options are recorded in `MODEL_VALIDATION_MATRIX.md`.\n- These public IDs do not prove that each model is enabled in the user's Codex client/account. The live model picker or App Server `model/list` response must confirm availability.\n- Next: capture the actual Codex model selector, then run the same read-only repository benchmark on each model that is selectable.\n\n## Live model selector evidence — 2026-11-15\n\n- User supplied a screenshot of the `最近使用的模型` subsection. It shows GPT-6.1 Sol with Max / 快速, GPT-6.1 Sol with Max / 标准, and GPT-6 Astra with 高 / 标准.\n- This is recent-use evidence, not a full catalog listing and not proof of fresh selection or successful benchmark execution. Terra and Luna were not shown; their availability remains unknown.\n- User subsequently confirmed that GPT-6 Astra, GPT-6.1 Sol, GPT-6.1 Terra, and GPT-6 Luna are all selectable in the Codex desktop app, with all reasoning tiers available for all four.\n- The model validation matrix records this user-confirmed availability. Comparative task benchmarks are still pending.\n\n## T02 Rust benchmark — completed and reviewed\n\n- Dependency-free benchmark crate committed at fixture SHA `97c862b03daea0937d5a1a404a9300313a583d8b` on `benchmark/t02-rust-service`.\n- Four isolated candidate branches created from that exact SHA: `benchmark/t02-astra`, `benchmark/t02-sol`, `benchmark/t02-terra`, `benchmark/t02-luna`.\n- Each candidate may modify only `benchmarks/t02-rust-service/src/lib.rs`; contract tests, Cargo manifest and task specification are fixed.\n- This is a disposable benchmark, not production application code. Four candidate output bundles were submitted and reviewed; provisional scores and findings are recorded in `MODEL_VALIDATION_MATRIX.md`. No hidden-test or additional model-comparison round will be run unless requested by the user.\n\n## Immediate next execution order

1. Review the FND-003-DEPLOY and FND-005 evidence and PRs. FND-004 is accepted, with no additional model comparison planned.
2. Obtain formal non-author GitHub review for FND-006 on PRs #5 and #6. G01 reviews the FND-009 implementation and Windows evidence on PR #7.
3. Complete FND-007 validation once PR #1 has an eligible independent approval. Preserve its draft status and have G01 check approval and CI on the same head.
4. Run the FND-010 controlled multi-agent workflow pilot with independent QA.
5. Obtain FND-011 independent Foundation review and human acceptance before starting P0-02 implementation.

## Definition of done

A task is done only when:
- its deliverables exist on a branch;
- required commands were actually executed;
- an independent reviewer checked the result;
- evidence is linked in the task record;
- no unapproved architecture change was introduced.

Never mark an item complete based only on a generated plan or configuration file.
