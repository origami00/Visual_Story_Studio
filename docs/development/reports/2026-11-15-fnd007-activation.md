# FND-007 main-governance 启用与 PR #1 验证

## A. 本轮概览

2026-11-15（Asia/Shanghai），A01 协调、F01 主责、G01 待复核。所有者已开通 GitHub Pro，确认仓库保持私有，授权按 PR #9 启用 `main-governance` 并核对 PR #1。所有者完成 GitHub Confirm access 后，GitHub 于 22:29 自动保存规则。本轮状态为 `validation`。[生效规则](https://github.com/origami00/Visual_Story_Studio/rules/27316392)

## B. 实际成果

- GitHub 仅新增一条 Branch Ruleset `27316392`，名为 `main-governance`，Active，包含条件仅 `refs/heads/main`，无排除及绕过账号。
- 必须走 PR，至少 1 个批准，推送新提交时撤销过期批准。唯一全量必过检查为 GitHub Actions 的 `validate-foundation`，来源 app ID `15368`。强推和删除均受限。
- 本轮文件范围为两张任务板、项目状态与交接、治理方案、试运行准备、Git 工作流、路线图、本报告和 JSON。只读核对了 PR 状态和检查，仓库权限、合并和可见性未调整。

## C. Git 变更

| 对象 | 读回值 |
|---|---|
| `main` | `80bf79bd5490c10ec26824bc1f6a59f96237dd76`，`protected=true` |
| [PR #1](https://github.com/origami00/Visual_Story_Studio/pull/1) | base 为 `main`，head `9868b68e078ff526bd1138b8be1778221dd4a696`。Draft，未合并 |
| [Draft PR #9](https://github.com/origami00/Visual_Story_Studio/pull/9) | 独立分支 `codex/fnd006-007-followup`，本轮文档从 `94a2674a192fa43e0552aa2842b94a66b21bb947` 追加 |

本轮改动路径及实际平台参数见[结构化证据](2026-11-15-fnd007-activation.json)。前次 Free 套餐和未启用记录留在[历史核验报告](2026-11-15-fnd006-007-followup.md)。

## D. 质量验证

| 操作 / 入口 | 实际结果 |
|---|---|
| `git -C F:/VSS-Worktrees/fnd006-007-followup status --short --branch`、`git -C F:/VSS-Worktrees/fnd006-007-followup rev-parse HEAD` | 退出 0。独立工作树干净，基线为 `94a2674a192fa43e0552aa2842b94a66b21bb947` |
| `GET /rulesets`、`GET /rulesets/27316392` | 成功。生效范围、规则参数、空绕过名单及 `current_user_can_bypass=never` 与批准内容一致 |
| `GET /branches/main` | `protected=true`，同一 `main` SHA。经典保护子对象显示关闭，有效配置见 Ruleset 专用接口 |
| `GET /branches/main/protection`、`GET /rules/branches/main` | 分别为集成权限 403 `Resource not accessible by integration` 和连接器路由 400。使用 Ruleset 明细和 PR #1 页面核实 |
| `GET /pulls/1`、审查列表、PR #1 页面 | `mergeable_state` 从启用前 `clean` 变为 `blocked`。页面显示 `Approvals 0/1 – Review required`，审查列表为空 |
| `GET /commits/9868b68e078ff526bd1138b8be1778221dd4a696/check-runs` 与 PR #1 Checks | 页面显示 2/2 成功。同名检查的 `pull_request` 和 `push` 上报均在当前 head，均标为 Required。同一个 Ruleset 条目绑定同一个来源。[PR 检查](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403/job/132714603396) · [push 检查](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682054281/job/132714589756) |

| `git ls-remote --exit-code origin refs/heads/codex/fnd006-007-followup refs/heads/main` | 退出 0，报告分支和 main 与本轮已知 SHA 一致 |
| `git diff --cached --check`、`python -X utf8 -B -` | 退出 0，核对 10 个文档、48 个受 Git 跟踪的相对链接、A–G 与规则/审批证据一致性 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1` | 退出 0，8 个必需文件、30 个岗位及 Windows/无 Docker 政策检查通过 |

当前 head 未变化，因此直接复用 CI。本轮验证审批门禁的阻断状态。缺少符合条件的非作者，批准满足后及新提交触发撤销的路径均待验证。强推和删除仅回读配置。没有尝试推送 main、合并、改权限或运行试用任务。文档校验与提交对应的 CI 见 PR #9。

## E. 项目进度

| 任务 | 状态 | 证据 |
|---|---|---|
| FND-006 | review | A02 技术复核已归档，PR #5 和 #6 的 head 一致，GitHub 审查均为 0 |
| FND-007 | validation | 规则已生效，实际 PR 上的必过 CI 和审批阻断已核实 |
| FND-010 | blocked | 两项前置仍待全部放行，H01/F01 未派发 |
| FND-011 | blocked | 等待 Foundation 退出条件、G05 独立 QA 与人工验收 |

## F. 尚待验证

所有者已说明目前没有协作者。PR #1 仍为草稿，审批门禁通过侧和 G01 独立复核待补。未运行 Rust、Tauri、SQLite、隔离集成测试或试运行，当前交付范围为 GitHub 治理与文档同步。

## G. 下一步

具备合格独立审查者后，处理 PR #5、#6 的 GitHub 审查，在 PR #1 当前 head 回读实际批准与 CI 门禁，由 G01 独立复核。FND-006 与 FND-007 均放行后，A01 才从同一确认 SHA 派发 H01、F01，G05 独立 QA。权限及合并继续由所有者逐项授权。
