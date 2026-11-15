# FND-007 Git 治理与 FND-010 准备开发报告

## A. 本轮概览

2026-11-15，开发会话 `ac80ee33-6c5f-4f30-9496-b4dfbd769eab`。A01 协调，F01 主责，G01 待审。FND-007 和 FND-010 保持 `blocked`，隔离验证与文档交付进入 `review`。

## B. 开发成果

复核 main 的保护状态、必过检查、审批和合并权限。建立了可审查的单条主分支规则方案，并准备两个路径互斥的 FND-010 任务包。改动范围为 Git 工作流、治理与试运行准备、两张任务板、项目状态、交接、路线图与本轮报告。[治理方案](../FND007_GOVERNANCE_PLAN.md) · [并行试运行准备](../FND010_PILOT_PLAN.md)

## C. Git 变更

默认分支为 `main`，头提交 `80bf79bd5490c10ec26824bc1f6a59f96237dd76`。隔离分支 `codex/fnd007-governance` 从 PR #7 的 `70d8b6f768ba54a3461eb3471a5fda58585e7b4e` 建立。首个治理提交 `8169b831485b0312b66ef641e9bdd49e225c49b4` 已推送并进入 [Draft PR #8](https://github.com/origami00/Visual_Story_Studio/pull/8)。原工作树上 `foundation/bootstrap` 的状态仍包含既有未跟踪 `error.log`。

下表记录 PR #1 至 #7 审计时的 base、head、同 SHA 的 pull_request CI 与 GitHub review 数。七个 PR 均为开放草稿。

| PR | base 与 SHA | head 与 SHA | CI | GitHub review 数 |
|---|---|---|---|---:|
| [#1](https://github.com/origami00/Visual_Story_Studio/pull/1) | `main` / `80bf79b` | `foundation/bootstrap` / `9868b68` | [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403) success | 0 |
| [#2](https://github.com/origami00/Visual_Story_Studio/pull/2) | `foundation/bootstrap` / `9868b68` | `codex/unified-roadmap` / `8d485ea` | [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43685870646) success | 0 |
| [#3](https://github.com/origami00/Visual_Story_Studio/pull/3) | `codex/unified-roadmap` / `8d485ea` | `codex/fnd005-toolchain` / `862762b` | [FND-005 Native Compatibility](https://github.com/origami00/Visual_Story_Studio/actions/runs/43689353243) success | 0 |
| [#4](https://github.com/origami00/Visual_Story_Studio/pull/4) | `codex/fnd005-toolchain` / `862762b` | `codex/fnd003-deploy` / `05f28ed` | [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43693504814) success | 0 |
| [#5](https://github.com/origami00/Visual_Story_Studio/pull/5) | `foundation/bootstrap` / `9868b68` | `codex/fnd006-cloud-smoke` / `689b793` | [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43695570227) success | 0 |
| [#6](https://github.com/origami00/Visual_Story_Studio/pull/6) | `codex/fnd003-deploy` / `05f28ed` | `codex/fnd006-evidence` / `088d35b` | [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43696060813) success | 0 |
| [#7](https://github.com/origami00/Visual_Story_Studio/pull/7) | `codex/fnd006-evidence` / `088d35b` | `codex/fnd009-isolation` / `70d8b6f` | [FND-009 Windows Environment Isolation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43700662516) success · [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43700662433) success | 0 |

PR #7 的当前 head 与上一轮验证记录一致。Git 比较退出 0，复用上轮 Windows 6 项合成测试及 48 次拒绝的证据。G01 仍待提交独立审查。

## D. 质量验证

| 操作 | 实际结果 |
|---|---|
| `git ls-remote --symref origin HEAD`、`git fetch --no-tags origin main codex/fnd009-isolation`、`git diff --exit-code` 核对 PR #7 | 命令退出 0。默认分支和 PR #7 的 SHA 与 GitHub 一致 |
| GitHub GET 仓库与 `/branches/main` | `private=true`、`protected=false`、`protection.enabled=false`、`required_status_checks.enforcement_level=off`、检查列表为空 |
| GitHub GET `/branches/main/protection`、`required_status_checks`、`required_pull_request_reviews`、`enforce_admins`、`restrictions` | 各端点返回 403 `Resource not accessible by integration` |
| GitHub GET `/rulesets` | 403，提示需 GitHub Pro 或公开此仓库。按分支规则与协作者清单另遭连接器 URL 限制，协作者权限专用工具在参数校验层失败 |
| GitHub 仓库角色和合并设置 | 当前账号 `origami00` 的仓库元数据返回 `admin=true` 与 `push=true`，三种合并方式可用，自动合并关闭 |
| `git worktree add -b codex/fnd007-governance ...` | 退出 0。新工作树干净；重复 `git worktree add --no-checkout` 同分支退出 128，Git 明确拒绝，未生成第二工作树 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、文档链接检查、`git diff --cached --check` | 退出 0。8 个必需文件、30 岗位和 4 个文档相对链接通过 |
| 从父目录调用本仓库 validator 的绝对路径 | 原脚本退出 1，报缺少必需文件。用于 FND-010-B 的改动前证据 |
| `git push --set-upstream origin codex/fnd007-governance`、创建 Draft PR、`Export-DevelopmentSession.ps1` | 推送和快照退出码均为 0。PR #8 的原始 head 与本地一致，快照记录 9 项 Git 命令 |
| PR #8 的隔离 CI | [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43703118125) 在 `8169b83` 成功。检查名 `validate-foundation` 来自 GitHub Actions，其余原生工作流按路径省略 |

本轮直接验证了任务分支、Worktree、PR 和 CI 的交接。在 main 的实际门禁验证和任意合并仍需所有者授权。FND-010 并行执行、计时、独立 QA 与失败接管尚未运行。[结构化证据](2026-11-15-fnd007-development-report.json)

## E. 项目进度

- FND-004 与 FND-008 为 `accepted`。
- FND-006 的云端交付、CI 和 Windows 复验证据完整，任务处于 `review`。
- FND-007 仍受主分支未保护、私有仓库功能及独立审查门禁限制。
- FND-010 等待 FND-006 的审查处置和 FND-007 放行。两个准备包没有派发。
- FND-011 等待依赖、独立 QA 和人工验收。

## F. 风险和决策

推荐保留私有仓库。已有套餐如果不提供该功能，GitHub Pro 是个人私有仓库的支持方案，涉及周期费用。拟议规则只作用于 main，要求通过 PR、1 个独立批准和 GitHub Actions 的 `validate-foundation`，并保护主分支历史。`windows-native` 和 `isolation` 是实际存在的路径条件检查，对相关 PR 单独核对。设为全量必过会阻塞不触发该工作流的 PR。

## G. 下一步

所有者确认套餐和已经有写权限的非作者审查者，并明确批准治理方案。待实际规则生效后，核对 main 规则状态和真实 PR 的 CI、批准门禁。然后按任务板重新检查 FND-010 前置并派发两个试运行任务。
