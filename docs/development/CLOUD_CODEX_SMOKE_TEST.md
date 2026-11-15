# FND-006：Codex Cloud 交付演练

本手册用于已有云环境与 Windows 的同一提交交接。A01 主责，A02 在 Windows 独立复验；只有独立审查和必要验证完成后才能验收。参见 [任务板](FOUNDATION_TASK_BOARD.md)、[仓库指令](../../AGENTS.md) 和 [Git 治理](GIT_WORKFLOW.md)。本手册不代表 CI、Windows 复验或审批已通过。

## 1. 云端读取与基线确认

在实际挂载的 `origami00/Visual_Story_Studio` 仓库运行并记录输出及每条退出码：

```bash
pwd
uname -a
git --version
git status --porcelain=v1
git branch --show-current
git remote -v
git worktree list
```

确认工作树干净、origin 指向目标仓库；读取 `AGENTS.md` 和任务板。旧挂载分支可能尚无这些文件，此时从下面核实的基线读取。发现已有修改、远端不符或无法取得正确基线，应保留现场并向 A01 报告，不重置、不清理、不重新配置环境。

本次固定基线为 `9868b68e078ff526bd1138b8be1778221dd4a696`：

```bash
git ls-remote origin refs/heads/foundation/bootstrap refs/heads/codex/fnd006-cloud-smoke
git fetch origin foundation/bootstrap:refs/remotes/origin/foundation/bootstrap
git rev-parse origin/foundation/bootstrap
git branch --list codex/fnd006-cloud-smoke
```

远端跟踪 SHA 必须与固定基线完全相同。若任务分支已存在且无法证明属于本任务，停止并交接；不得覆盖。确认后运行：

```bash
git switch -c codex/fnd006-cloud-smoke 9868b68e078ff526bd1138b8be1778221dd4a696
```

## 2. 唯一文件、验证与草稿 PR

只允许新增本文件 `docs/development/CLOUD_CODEX_SMOKE_TEST.md`，采用 UTF-8；不改 PR #4 涉及的其他路径、工作流或用户其他工作树。检查本文件所有相对 Markdown 链接是否能从所在目录解析到现有文件，再运行：

```bash
git add -- docs/development/CLOUD_CODEX_SMOKE_TEST.md
git diff --cached --check
git diff --cached --name-status
git diff --cached --stat
git diff --name-only
git ls-files --others --exclude-standard
command -v pwsh
```

暂存范围必须只有本文件且为新增，其他未暂存或未跟踪变更必须为空。记录链接检查命令、目标和退出码。若有 PowerShell，运行 `pwsh -NoProfile -File scripts/validate-foundation.ps1` 并记录实际退出码；缺少时写明未运行及原因，不安装或改云设置来伪造 Windows 证据。[验证脚本](../../scripts/validate-foundation.ps1) 的云端结果不能替代 Windows 复验。

验证后使用带 FND-006 的提交消息：

```bash
git commit -m "FND-006: document the Codex Cloud handoff smoke test"
git rev-parse HEAD
git diff 9868b68e078ff526bd1138b8be1778221dd4a696 HEAD --name-status
git status --porcelain=v1
git push -u origin codex/fnd006-cloud-smoke
gh pr create --draft --base foundation/bootstrap --head codex/fnd006-cloud-smoke --title "FND-006: document the Codex Cloud handoff smoke test" --body-file /tmp/fnd006-pr-body.md
```

先在仓库外的正文文件中填写实际范围、基线、提交 SHA、验证结果和待复验事项。仅使用已有仓库凭据或云会话支持的 GitHub 发布操作；不输出或索取凭据、不推 main、不合并、不审批、不启用自动合并。

## 3. 核对 PR 当前 head 的 CI

[Foundation Windows Validation 工作流](../../.github/workflows/foundation-windows.yml) 对 base 为 `foundation/**` 的 `pull_request` 事件运行。打开新草稿 PR，记录 URL、base、head 分支和当前完整 head SHA；在 Checks 中打开该工作流的本次运行，核对它属于这个 PR 的当前 head，记录 run/job URL、事件、状态、结论与失败步骤。PR 工作流可能检出合并测试提交，不能将该 SHA 与 head 混淆。旧提交的绿色结果不能作为当前 head 的证据；每次追加提交都应重新核对。没有运行、排队或失败均如实交接，不能先写为通过。

## 4. A02 在 Windows 获取同一 SHA

在现有 Windows 仓库先检查 `git status --porcelain=v1` 和 `git worktree list`，保留其他任务现场。在独立且尚不存在的目录创建复验工作树，以下 `<HEAD_SHA>` 必须替换为 PR 当前完整 head SHA：

```powershell
git fetch origin codex/fnd006-cloud-smoke
git rev-parse FETCH_HEAD
git worktree add --detach ..\Visual_Story_Studio-fnd006-validation <HEAD_SHA>
Set-Location ..\Visual_Story_Studio-fnd006-validation
git rev-parse HEAD
pwsh -NoProfile -File scripts/validate-foundation.ps1
$validationExit = $LASTEXITCODE
Write-Output "validator exit=$validationExit"
git status --porcelain=v1
```

逐条检查退出码并在失败处停止；FETCH_HEAD、工作树 HEAD 和 PR 当前 head 必须相同才运行验证。记录 Windows/PowerShell 版本、实际命令、完整 SHA、脚本输出及退出码；退出 0 只证明 Foundation 脚本检查通过，不证明 Tauri 应用构建或其他未执行检查通过。若 PR head 改变，重新获取并复验新 SHA。

## 5. 证据与失败交接

交给 A01/A02 的记录必须包含：任务及角色、云端目录/系统/Git 版本、初始状态与远端、固定基线、实际变更路径、分支与完整提交 SHA、每条检查/提交/发布命令及退出码、链接检查结果、草稿 PR 和对应 CI run/job URL、Windows 复验结果或未运行原因、独立审查状态。

认证、网络、连接器或发布权限受限时，保留云端分支、提交和差异；记录失败命令、退出码及脱敏错误，不写成已发布。在云端界面选择发布当前分支并创建 Draft PR，明确 head 为 `codex/fnd006-cloud-smoke`、base 为 `foundation/bootstrap` 和上述标题；发布后再次核对远端 head 等于已保存提交。若界面也不可用，交接云端提交 SHA 和未发布状态，由主会话继续处理。CI/Windows 失败时附失败步骤和日志链接交给 A01/A02，不修改其他路径绕过验证，不把本任务标成 done。
