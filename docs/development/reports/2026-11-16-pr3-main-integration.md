# Visual Story Studio FND-005 主干整合 DevelopmentReport

## A. 本轮概览

- 日期 2026-11-16（Asia/Shanghai）。FND-005 主责 E03，F01 执行 Git 和 CI，A01 协调，G01 独立复核。状态 `review`。
- 将 PR #3 接到已合入 #2 的当前主干，保留原分支历史、工具链审计和锁定依赖。所有者将在独立复核后决定是否授权合并。

## B. 开发成果

- 两份任务板合入 `main` 的治理和任务进度，逐行保留 FND-007 `accepted`、FND-006 `review` 及既有历史。统一任务板保留 #3 的 PATH、LINK、DEPS、SQLITE、TAURI 五个原生验证子任务。
- `AGENTS.md`、`docs/development/GIT_WORKFLOW.md` 和 Foundation 工作流沿用 `main`。原 #3 的原生 CI、工具链脚本、夹具、spike、锁文件和历史 FND-005 证据保持原 Git blob。
- 独立 Windows 验证范围包括进程级 Rust PATH、依赖审计、SQLite WAL/Online Backup/恢复和 Tauri x64 debug 构建。正式应用与驾驶舱仍受 G1 准入。

## C. Git 变更

| 项目 | 记录 |
|---|---|
| 已回读的 [PR #2](https://github.com/origami00/Visual_Story_Studio/pull/2) 与 main | 合并提交 `910e288fdc27d68388c6fbe67d04af1d6d95aa6b`，当前主干 |
| PR #3 原 head | `862762b35ea17717d78b6d5f84185bfa19902808` |
| 原目标与当前目标 | `codex/unified-roadmap` → `main` |
| 发布分支 | `codex/fnd005-toolchain`，[PR #3 完整差异](https://github.com/origami00/Visual_Story_Studio/pull/3/files) |
| 当前 head 的验证入口 | [GitHub Checks](https://github.com/origami00/Visual_Story_Studio/pull/3/checks) |

- 在 `F:/VSS-Worktrees/fnd005-main-sync-20261116` 的独立工作树保留两个父提交，快进交付到原来源分支。发布 head、两项 CI 的直接链接及其基线回读记录在 PR 正文与资料空间。

## D. 质量验证

| 实际执行 | 结果 |
|---|---|
| `git fetch --no-tags origin`、`git ls-remote --symref`、GitHub PR 与 Actions 回读 | 退出 0，核对 PR #2 已合入、main、PR #3 原 head/base 和历史检查 |
| `git merge --no-commit --no-ff <main SHA>` | 退出 1，复现两份任务板冲突。消解后无未合并索引，`git diff --cached --check` 退出 0 |
| `git diff --cached --exit-code` 对照两侧关键内容 | 退出 0，main 的治理和 Foundation CI 以及原 #3 的原生 CI、脚本、锁文件、spike 和历史证据一致 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1` | 退出 0。8 个必需文件、30 个唯一岗位及 Windows 原生/无 Docker 检查 |
| `pwsh -NoProfile -File tests/development/test-session-evidence.ps1` | 退出 0。隔离合成 Git 现场、命令取证和拒绝场景 |
| `powershell.exe -NoProfile -NonInteractive -File tests/toolchain/test-toolchain-path.ps1` | 退出 0。PowerShell 5.1 进程与子进程恢复 Rust PATH，重复初始化幂等 |
| `pwsh -NoProfile -File tests/toolchain/test-toolchain-path.ps1` | 退出 0。PowerShell 7 同一夹具验证，持久 User PATH 保持原值 |
| 原 head 的 [windows-native](https://github.com/origami00/Visual_Story_Studio/actions/runs/43689353243/job/132736488820) | `862762b35ea17717d78b6d5f84185bfa19902808` 的历史成功记录。其结果归档在原 head |
| [本轮 GitHub 检查](https://github.com/origami00/Visual_Story_Studio/pull/3/checks) | 独立检查要求 `validate-foundation` 与 `windows-native` 均针对发布 head 和当前 main。最终 job 链接记录于 PR 正文及路线图 |

- 11 月 15 日的本机可见 UI、IPC 回执、正常退出、PDB 及耗时，分别绑定原报告的提交和 EXE SHA。当前原生 CI 执行锁定的 Tauri debug 构建；交互 UI 与实际启动耗时由本机独立记录支持。
- 本轮本地验证运行了脚本与合成夹具。Release、安装包、签名、其他主机安装、生产数据迁移、完整安全扫描与 FND-011 验收不在本次范围。Tauri 桌面界面和 IPC 保留原本机证据，本轮未重新进行交互运行。

## E. 项目进度

| 任务 | 状态 | 当前依据 |
|---|---|---|
| FND-005 | review | 待所有者复核当前 PR #3 的固定 head、CI 与范围 |
| FND-007 | accepted | 沿用主干已完成的治理与回读证据 |
| FND-006 / FND-009 | review | 保留各自交付与复核条件 |
| FND-010 / FND-011 | blocked | FND-006 和后续独立 QA / 所有者正式验收继续按前置要求推进 |

## F. 风险和问题

- Windows 原生环境和依赖均依据固定版本。原本地首个辅助程序启动偏慢的原因尚未定位。SQLx 与主应用 rusqlite 候选仍作为两套独立依赖解析。
- PR #4 仍以上游 #3 来源分支为基线，接续需重核其差异、合并状态和对应 CI。
- 合入前可将 PR #3 转回草稿或关闭。原 head 保留在 Git 历史，需要复查时可从其新开分支。若正式合入后需回滚，通过独立 revert PR 撤销 #3 在 main 的合并提交，并重新核对适用 CI。FND-005 只新增合成 spike 与基础工具链材料，不涉及用户库恢复。

## G. 下一步

1. 所有者复核 [PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3) 的完整差异、指定 head 与同 head 的两项 CI，另行授权后再合并并回读结果。
2. 接续 [PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4) 前重新核对 base、差异和 CI。FND-010/011 继续依正式验收条件执行。
