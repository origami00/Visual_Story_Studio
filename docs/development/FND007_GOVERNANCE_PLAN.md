# FND-007 GitHub 治理核验与启用方案

2026-11-15 由 A01 协调、F01 主责，G01 已对当前规则和阻断证据完成独立只读复核。FND-007 为 `validation`。[G01 复核](reviews/2026-11-15-fnd007-g01-review.md)

## 启用后的实际状态

所有者开通 GitHub Pro、授权启用并完成 GitHub Confirm access。规则于 22:29（Asia/Shanghai）保存为 Active，编号 `27316392`。REST 回读确认仅匹配 `refs/heads/main`、绕过名单为空、当前账号没有绕过权限。规则要求 PR、1 个独立批准、新提交撤销旧批准、GitHub Actions 的 `validate-foundation`，并禁止强推和删除。[生效规则](https://github.com/origami00/Visual_Story_Studio/rules/27316392)

`GET /branches/main` 返回 `protected=true`。其经典保护子对象仍显示关停，实际生效的 Ruleset 已从其专用接口核实。[PR #1](https://github.com/origami00/Visual_Story_Studio/pull/1) 的 `validate-foundation` 标为 Required 且成功，审批为 0/1，REST `mergeable_state=blocked`。已核对缺批准的阻断。待有写权限的非作者提交批准后，由 G01 在同一 head 复核审批及 CI。PR #1 保持草稿。[启用与实测报告](reports/2026-11-15-fnd007-activation.md)

PR #8 保存原治理方案和隔离分支演练。下文保留启用前的观测和 PR #9 的配置依据。

## 启用前的设置与验证范围

仓库 `origami00/Visual_Story_Studio` 属于个人账号 `origami00`，可见性为 private。GitHub API 和 `git ls-remote --symref origin HEAD …` 确认默认分支 `main` 为 `80bf79bd5490c10ec26824bc1f6a59f96237dd76`。所有者账单概览显示 GitHub Free。仓库 Rulesets 页面无已创建条目，新建 Branch Ruleset 表单提示当前私有仓库的规则不会生效。

| 项目 | 当前证据 | 待补齐 |
|---|---|---|
| 分支保护 | `GET /branches/main` 返回 `protected=false` 和 `protection.enabled=false` | 在 GitHub 建立并读回生效规则 |
| 必过检查 | 同一响应的 `enforcement_level=off`，`contexts=[]`，`checks=[]` | 要求 GitHub Actions 上报的 `validate-foundation` |
| 独立审批 | `GET /branches/main/protection/required_pull_request_reviews` 返回 403 `Resource not accessible by integration`。本轮 PR #1、#5、#6、#7、#8 的 review 列表均为空 | 设置 1 个独立批准，核实非作者的写权限及真实审批 |
| 直接推送与管理员例外 | `GET /branches/main/protection` 和 `/enforce_admins` 返回 403 `Resource not accessible by integration`。分支摘要显示 `main` 的保护关闭 | 通过 PR 规则和空 bypass list 强制执行，项目的 main 直推禁令持续适用 |
| Ruleset | `GET /rulesets` 返回 403 `Upgrade to GitHub Pro or make this repository public to enable this feature.`。所有者设置显示当前为 Free，列表无规则 | 所有者决定是否升级到能为个人私有仓库执行 Branch Ruleset 的套餐 |
| 按分支读取规则与协作者清单 | 连接器 Fetch 对 `GET /rules/branches/main` 和 `GET /collaborators?affiliation=all&per_page=100` 返回 400 路由限制。专用权限查询成功确认 `origami00` 为 admin，同一身份是本轮各草稿作者。所有者 Collaborators 页面要求 `Confirm access` | 所有者重新认证后核对现有协作者，提供有写权限且非作者的 GitHub 登录名。已有适任者可直接使用现有权限 |
| 合并权限 | 当前连接账号为 `origami00`。仓库元数据返回 `permissions.admin=true` 和 `permissions.push=true`。merge commit、squash、rebase 均可用，auto merge 关闭 | 仓库角色属于基础权限。实际合并能力取决于 PR 状态和后续规则，由有写权限、获任务授权的人操作。当前草稿和审核证据另行核对 |

上表的两类 403 分别来自保护详情对集成身份的访问限制和 Ruleset 功能的套餐限制。能通过连接器读到仓库的角色标记，并创建分支和 PR，仍需按具体端点授权核对管理能力。独立批准的先决条件是审查角色由不同于作者的 GitHub 身份承担，并具备仓库写权限。是否新增权限由所有者单独决定。[GitHub 合并权限](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/merging-a-pull-request)

## 从实际 CI 获取的检查名称

| 检查 run 的 name | 上报来源 | 佐证 | 建议用法 |
|---|---|---|---|
| `validate-foundation` | GitHub Actions，app ID 15368 | [PR #1 的 main 目标运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403/job/132714603396)，[PR #7 的当前提交运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43700662433/job/132770856782) | 本轮仅此项作为 main 全量必过检查 |
| `windows-native` | GitHub Actions，app ID 15368 | [PR #3 的运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43689353243/job/132736488820) | 工具链与 spike 变更按路径验证 |
| `isolation` | GitHub Actions，app ID 15368 | [PR #7 的运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43700662516/job/132770856823) | 环境隔离变更按路径验证 |

当前默认分支的树中没有 `.github`。PR #1 已在目标为 main 的 pull_request 事件产生 `validate-foundation`，以该 check run 证明首次落地入口存在。两个原生工作流启用了 `paths`，文档改动会跳过。将这两个名称设置成全量必过会造成与其路径无关的 PR 等不到报告，相关改动由审查时核对本 PR 对应的成功运行。[GitHub 路径过滤对必过检查的影响](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/skip-workflow-runs)

## PR #9 获授权的最小设置

保留私有仓库。启用前，GitHub 官方资料和 REST 403 指向 GitHub Pro，Free 的 Branch Ruleset 表单提示规则不生效。所有者开通 Pro 后，Rulesets 查询恢复，实际规则与 PR 门禁已在本页首段回读。[账单概览](https://github.com/settings/billing) · [GitHub Ruleset 套餐与权限](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/about-rulesets)

在 [Collaborators](https://github.com/origami00/Visual_Story_Studio/settings/access) 完成所有者认证并检查现有访问权限。确认有效的非作者 Write 或更高权限账号后，由对方审查 PR #5 和 #6 的当前 head。只有没有适任协作者时才需所有者指定账号并授权授予最低所需权限。应用分支保护也需所有者明确授权，可由所有者在 [Settings → Rulesets → New branch ruleset](https://github.com/origami00/Visual_Story_Studio/settings/rules/new?target=branch) 按下表保存。

| 设置 | 拟用值 | 影响 |
|---|---|---|
| Ruleset 名称与范围 | `main-governance`，状态 Active，Include by pattern 为 `main`，Bypass list 为空 | 规则只匹配现有主分支，管理员和集成受同一门禁约束 |
| Require a pull request before merging | 开启，审批数 1，Dismiss stale pull request approvals when new commits are pushed 开启 | 有写权限的非作者批准后才能进入合并，新提交需要刷新审批 |
| Require status checks to pass | 开启，选择 `validate-foundation`，预期来源 GitHub Actions | main 变更缺少或失败的有效检查会阻止合并 |
| Restrict deletions 和 Block force pushes | 开启 | 保护主分支历史 |
| 普通合并方式 | 保留现有 merge commit、squash、rebase，auto merge 关闭 | 现有获授权人员仍按任务完成审查后逐次处理合并 |

审批数量、检查名称和目标分支均属于此次拟议授权范围。一个已获仓库写权限的非作者可以担任独立审查者。若现有参与人权限不足，先提交最小权限调整以供所有者批准。[创建 GitHub Ruleset](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/creating-rulesets-for-a-repository)

启用后回读 `main-governance` 为 Active、目标仅 `refs/heads/main`、空 bypass list、PR 与审批参数、必过检查来源以及强推和删除限制。核对 `main` 的有效规则，连接器权限不足时用所有者设置页回读。真实验证入口为 base 指向 `main` 的 [Foundation PR #1](https://github.com/origami00/Visual_Story_Studio/pull/1)，当前仍为草稿，候选 head `9868b68` 已有 [pull_request 检查](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403/job/132714603396)。待该 PR 按流程进入 ready for review，在实际 head 对照审批、必过 CI 与合并门禁。PR #5 至 #8 的 base 均为工作分支，其绿色检查无法证明 `main` 门禁生效。

部署、阻断回读和 G01 独立复核已完成。待有效独立批准后核对同一提交的审批和 CI 门禁。`main` 禁止直接推送，实测其门禁以有效规则和真实 PR 为证据。任何合并单独取得授权。
