# FND-006、FND-007 审查跟进报告

## A. 本轮概览

2026-11-15（Asia/Shanghai），A01 协调。FND-006 由 A01 主责，A02 的技术复核已归档。FND-007 由 F01 主责，G01 独立复核现有门禁证据。交接基线为 Draft PR #9 的 `39c7c205ed2aba64cd7cad7997117588b3d7b75a`。[启用报告](2026-11-15-fnd007-activation.md)

## B. 实际成果

- 回读仓库规则、四个 PR 的当前 head、CI 和审查。四个 head 与交接一致，复用原有证据。
- G01 在只读会话独立核对规则范围、必过检查、审批条件及 PR #1 的阻断证据。未发现新增配置错误，合格批准后的同 SHA 回读仍待完成。[G01 复核](../reviews/2026-11-15-fnd007-g01-review.md)
- GitHub 所有者页面显示 **0 名协作者**。PR #1、#5、#6、#9 的作者均为 `origami00`，GitHub 审查记录均为 0。[Collaborators](https://github.com/origami00/Visual_Story_Studio/settings/access)
- 将新增证据写入任务板、交接、相关治理文件与本报告。修正上一份启用报告中的验证表断行。路径清单见[结构化证据](2026-11-15-fnd006-007-review-followup.json)。

## C. Git 快照

| PR | 本轮读到的完整 head | 对应 CI 结果 | GitHub 审查数 |
|---|---|---|---|
| [#1](https://github.com/origami00/Visual_Story_Studio/pull/1) | `9868b68e078ff526bd1138b8be1778221dd4a696` | [通过](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403/job/132714603396) · [通过](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682054281/job/132714589756) | 0 |
| [#5](https://github.com/origami00/Visual_Story_Studio/pull/5) | `689b7931663c51d763e8b22c353e2f1bc24769fb` | [通过](https://github.com/origami00/Visual_Story_Studio/actions/runs/43695570227/job/132755216742) | 0 |
| [#6](https://github.com/origami00/Visual_Story_Studio/pull/6) | `088d35bd9bf00cda8b328478be8ab47ddbf33364` | [通过](https://github.com/origami00/Visual_Story_Studio/actions/runs/43696060813/job/132756724724) | 0 |
| [#9](https://github.com/origami00/Visual_Story_Studio/pull/9) | `39c7c205ed2aba64cd7cad7997117588b3d7b75a` | [通过](https://github.com/origami00/Visual_Story_Studio/actions/runs/43725318840/job/132845870224) | 0 |

四份 PR 在回读时均为草稿，未合并。本轮文档继续交付到 [草稿 PR #9](https://github.com/origami00/Visual_Story_Studio/pull/9) 的独立分支，工作树 `F:/VSS-Worktrees/fnd006-007-followup`。新提交的校验结果记录在该 PR。

## D. 核对与验证

| 操作 | 实际结果 |
|---|---|
| `GET /rulesets/27316392` 和 `GET /branches/main` | 规则 Active，仅包含 `refs/heads/main`，绕过名单空。main SHA `80bf79bd5490c10ec26824bc1f6a59f96237dd76`，`protected=true`。[生效规则](https://github.com/origami00/Visual_Story_Studio/rules/27316392) |
| `GET /pulls/1`、四份 PR 元数据、审查列表和 `GET /commits/<head>/check-runs` | 当前四个 head 的 5 个 check run 均成功。PR #1 为 `blocked`，同 SHA 的前次页面证据为 Required 检查已通过、审批 0/1 |
| `GET /collaborators?affiliation=all&per_page=100` | 连接器 URL 路由 400。所有者设置页可读，直接访问人数为 0 |
| `git diff --exit-code 10ce2f2fbdcb9e61c63a377db0ff4446414672aa 39c7c205ed2aba64cd7cad7997117588b3d7b75a -- .codex/agents/vss_g01.toml .codex/config.toml AGENTS.md docs/development/AGENT_TASK_PROTOCOL.md` | 退出 0，G01 只读工作树的岗位与协议配置一致 |
| `git ls-remote --exit-code origin refs/heads/main refs/heads/codex/fnd006-007-followup refs/heads/codex/fnd007-governance` | 退出 0，main 与报告、父 PR 分支均匹配 |
| `codex exec --ignore-user-config --strict-config --sandbox read-only --json` | 退出 0，实际调用项目角色 `vss_g01`。独立审查完成后已回收该会话。[实际命令与结果](../reviews/2026-11-15-fnd007-g01-review.md) |
| `git diff --cached --check`、`python -X utf8 -B -` | 退出 0，核对 12 个文档、59 个跟踪相对链接、A–G 与同 SHA 审查证据 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1` | 退出 0，8 个必需文件、30 个岗位及 Windows/无 Docker 政策检查通过 |

G01 核实一条必过状态检查 `validate-foundation`，来源 GitHub Actions app ID 15368。PR #1 的 `pull_request` 与 `push` 两个成功结果属于同一个检查名。审批 0/1 与 Active 规则相符。草稿状态也会阻止合并，因此批准后只需在同一提交核对审批和 CI 是否满足，继续保留草稿。

本轮沿用 PR #5 同 SHA 的 Windows 复验和 PR #6 的交接证据。因没有合格批准人，PR #1 的批准后回读仍未执行。撤销过期批准、强推和删除限制沿用配置回读。当前是文档更新，未重跑原提交的 CI、Rust/Tauri/SQLite 或原生隔离测试。未创建 FND-010 分支或工作树。

## E. 项目状态

| 任务 | 状态 | 待完成 |
|---|---|---|
| FND-006 | review | 有写权限的非作者正式审查 PR #5 与 #6 |
| FND-007 | validation | PR #1 取得合格独立批准后，G01 在同一 head 核对审批与 CI |
| FND-010 | blocked | 等待 FND-006 和 FND-007 放行 |
| FND-011 | blocked | 等待全部退出条件、独立 QA 和人工验收 |

## F. 审查者交接与权限

| 待审 PR | 当前 head 与证据 | 需要的记录 |
|---|---|---|
| [PR #5 云端交付](https://github.com/origami00/Visual_Story_Studio/pull/5) | `689b793`。[当前 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43695570227/job/132755216742) · [A02 技术复核](../reviews/2026-11-15-fnd006-a02-review.md) | 对手册本身提交正式 GitHub 审查 |
| [PR #6 交接证据](https://github.com/origami00/Visual_Story_Studio/pull/6) | `088d35b`。[当前 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43696060813/job/132756724724) · [原始 Windows 验证报告](https://github.com/origami00/Visual_Story_Studio/blob/088d35bd9bf00cda8b328478be8ab47ddbf33364/docs/development/reports/2026-11-15-fnd006-development-report.md) | 对云端与 Windows 的同 SHA 交接记录提交正式 GitHub 审查 |
| [PR #1 审批门禁](https://github.com/origami00/Visual_Story_Studio/pull/1) | `9868b68`。[必过 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403/job/132714603396) · [G01 复核](../reviews/2026-11-15-fnd007-g01-review.md) | 审查者按实际结论提交审查。取得有效批准后回读审批和 CI，保留草稿 |

需要所有者指定一位不同于作者 `origami00` 的 GitHub 账号。如需代发邀请，需单独授权该账号成为这个个人私有仓库的协作者。此角色具有仓库读取与写入权限。[GitHub 个人仓库权限](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/repository-access-and-collaboration/permission-levels-for-a-personal-account-repository)

## G. 接续

有合格审查者后，核对其权限、当前 PR head 和实际审查结论。三份待审证据的核验完成后，只有 FND-006 与 FND-007 均放行，才由 A01 锁定同一基线、派发 H01 和 F01，并由 G05 进行独立 QA。FND-011 继续原验收流程。
