# FND-006 Codex Cloud 交付演练

## A. 本轮概览

FND-006 的主责为 A01，复验岗位为 A02，当前状态为 `review`。2026-11-15 在已配置的 `Visual_Story_Studio` Codex Cloud 环境完成一次单文件交付，随后由本地 Windows 会话在同一提交上复验。开发会话编号为 `05cb3d0e-8815-4ebb-a7cc-3be7205effe8`，云端执行会话编号为 `6af96f39-3780-8191-b01d-1e716ddd50ab`。

## B. 开发成果

云端新增 [Codex Cloud 交付演练手册](https://github.com/origami00/Visual_Story_Studio/blob/689b7931663c51d763e8b22c353e2f1bc24769fb/docs/development/CLOUD_CODEX_SMOKE_TEST.md)，说明如何定位基线、提交独立分支、创建草稿 PR、核验 CI 和在 Windows 复验同一 SHA。工作前与工作后均核对了变更范围。手册是唯一的云端变更，GitHub 显示新增 91 行。与 PR #4 的 49 个变更路径交集为空。任务板、项目状态、交接、路线图和本报告发布在独立的记录分支。

## C. Git 变更

| 记录 | 值 |
|---|---|
| 工作仓库 | `origami00/Visual_Story_Studio` |
| 云端起始挂载 | `/workspace/Visual_Story_Studio`，初始 `work` 定位到 main 的 `80bf79b` |
| PR 基线 | `foundation/bootstrap`，`9868b68e078ff526bd1138b8be1778221dd4a696` |
| 云端变更分支 | `codex/fnd006-cloud-smoke` |
| 云端提交与 Windows HEAD | `689b7931663c51d763e8b22c353e2f1bc24769fb` |
| GitHub 交付 | [Draft PR #5](https://github.com/origami00/Visual_Story_Studio/pull/5) |
| Windows 复验工作树 | `F:/VSS-Worktrees/fnd006-cloud-smoke`，分离 HEAD，验证后干净 |
| 交付记录分支 | `codex/fnd006-evidence`，base 为 PR #4 的 `codex/fnd003-deploy` |

## D. 质量验证

| 执行位置 | 实际命令或检查 | 结果 |
|---|---|---|
| Windows 调度 | `codex cloud list --env <环境 ID> --limit 3 --json` | 退出 1，提示该工作区没有可用云环境。桌面环境列表找到同名已配置环境，成功调度 Codex Cloud |
| 云端 Linux x86_64 | `git status --porcelain=v1`、`git ls-remote`、`git fetch origin foundation/bootstrap:refs/remotes/origin/foundation/bootstrap`、`git switch -c codex/fnd006-cloud-smoke 9868b68e078ff526bd1138b8be1778221dd4a696` | Git 2.52.0，挂载仓库已匹配，获取基线和切分支退出 0，读取仓库指令和 Foundation 任务板 |
| 云端 Linux x86_64 | Python UTF-8、暂存范围及 5 个相对链接检查，`git diff --cached --check` | 退出 0，唯一暂存文件是手册，其余工作树为空 |
| 云端 Linux x86_64 | `git commit -m "FND-006: document the Codex Cloud handoff smoke test"`，`git push -u origin codex/fnd006-cloud-smoke` | 均退出 0。远端分支 SHA 与云端提交一致 |
| 云端和 GitHub | 云端 GitHub 连接器创建草稿，`gh pr view 5 --json url,isDraft,baseRefName,headRefName,headRefOid,statusCheckRollup`，再经 GitHub REST 核对 | 连接器成功创建 PR #5。`gh pr view` 因 GraphQL Forbidden 退出 1。REST 确认草稿打开且 head/base 正确 |
| GitHub Actions | [Foundation Windows Validation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43695570227)，`pull_request`，head `689b793` | `validate-foundation` 成功，含 Foundation baseline 检查 |
| Windows x64 | `git fetch --no-tags origin codex/fnd006-cloud-smoke`、`git worktree add --detach`、`git rev-parse HEAD`、`git diff --check` | 退出 0，核对同一提交和父提交。差异仅新增手册，PR #4 路径交集为 0 |
| Windows x64 | `pwsh -NoProfile -File scripts/validate-foundation.ps1` | PowerShell 7.6.9，退出 0。8 个必需文件、30 个唯一岗位和 Windows 原生开发约束均通过 |
| Windows x64 | `python -X utf8 -B -` 复核手册，`Export-DevelopmentSession.ps1` 读取 Git 状态 | 均退出 0。成功解析 UTF-8，5 个链接均指向受 Git 跟踪的文件，最终工作树干净 |

本地用户时间 16:42 完成 Windows 复验。[JSON 报告](2026-11-15-fnd006-development-report.json)保留了 UTC 时间、实际命令结果和 Git 会话凭证。云端未运行 PowerShell 验证，因为该环境没有 `pwsh`。本次是 Foundation 文档交付演练，Tauri、数据库、驾驶舱及并行写入测试另有任务。Windows 复验来自运行在另一工作区的本地会话，GitHub 仍待独立审查。

## E. 项目进度

FND-006 从 `ready` 进入 `review`。云端提交、草稿、对应 CI 和 Windows 同一 SHA 复验均有证据。FND-010 与 FND-011 仍受既有验收条件约束。

## F. 风险和问题

GitHub CLI 的 GraphQL 查询权限和现有 GitHub 连接器的发布能力不同。复用本流程时，记录失败渠道并用实际可用的授权渠道核对 PR。已通过的 CI 和复验绑定 `689b793`。若草稿 head 改变，需针对新提交重新核验。

## G. 下一步

提交 PR #5 给独立审查，按仓库流程处理。当前可继续推进 FND-009 环境隔离。FND-007 的分支治理仍由仓库所有者处理，它与其他 Foundation 验收条件共同约束 FND-010。
