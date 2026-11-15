# FND-007 GitHub 治理核验与启用方案

2026-11-15 由 A01 协调，F01 主责，G01 独立审查。当前 FND-007 为 `blocked`。本记录和隔离分支演练进入 PR 审查。

## 当前设置和验证范围

仓库 `origami00/Visual_Story_Studio` 属于个人账号 `origami00`，可见性为 private。GitHub API 和 `git ls-remote --symref origin HEAD` 均确认默认分支为 `main`，提交为 `80bf79bd5490c10ec26824bc1f6a59f96237dd76`。

| 项目 | 当前证据 | 待补齐 |
|---|---|---|
| 分支保护 | `GET /branches/main` 返回 `protected=false` 和 `protection.enabled=false` | 在 GitHub 建立并读回生效规则 |
| 必过检查 | 同一响应的 `enforcement_level=off`，`contexts=[]`，`checks=[]` | 要求 GitHub Actions 上报的 `validate-foundation` |
| 独立审批 | `GET /branches/main/protection/required_pull_request_reviews` 返回 403 `Resource not accessible by integration`。PR #1 至 #7 的 review 列表均为空 | 建立最低 1 个独立批准的规则，并确认有权限的非作者审查者 |
| 直接推送与管理员例外 | 保护详情、`restrictions` 和 `enforce_admins` 都返回 403 `Resource not accessible by integration`。`main` 的已知保护状态为关闭 | 以 PR 为唯一进入受保护分支的路径，并核实规则生效且没有绕过例外。对 main 的直接推送按项目纪律保留禁令 |
| Ruleset | 两次 GET 返回 403 `Upgrade to GitHub Pro or make this repository public to enable this feature.` | 所有者确认私有仓库具备套餐能力 |
| 按分支读取 rules 与协作者清单 | GitHub 连接器的 Fetch 返回 400 路由限制。协作者权限专用调用在参数校验层失败 | 用所有者页面核对规则及审查者现有权限 |
| 合并权限 | 当前连接账号为 `origami00`。仓库元数据返回 `permissions.admin=true` 和 `permissions.push=true`。merge commit、squash、rebase 均可用，auto merge 关闭 | 仓库角色属于基础权限。实际合并能力取决于 PR 状态和后续规则，由有写权限、获任务授权的人操作。当前草稿和审核证据另行核对 |

上表的两类 403 分别来自保护详情对集成身份的访问限制和 Ruleset 功能的套餐限制。能通过连接器读到仓库的角色标记，并创建分支和 PR，仍需按具体端点授权核对管理能力。独立批准的先决条件是审查角色由不同于作者的 GitHub 身份承担，并具备仓库写权限。是否新增权限由所有者单独决定。[GitHub 合并权限](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/merging-a-pull-request)

## 从实际 CI 获取的检查名称

| 检查 run 的 name | 上报来源 | 佐证 | 建议用法 |
|---|---|---|---|
| `validate-foundation` | GitHub Actions，app ID 15368 | [PR #1 的 main 目标运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403/job/132714603396)，[PR #7 的当前提交运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43700662433/job/132770856782) | 本轮仅此项作为 main 全量必过检查 |
| `windows-native` | GitHub Actions，app ID 15368 | [PR #3 的运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43689353243/job/132736488820) | 工具链与 spike 变更按路径验证 |
| `isolation` | GitHub Actions，app ID 15368 | [PR #7 的运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/43700662516/job/132770856823) | 环境隔离变更按路径验证 |

当前默认分支的树中没有 `.github`。PR #1 已在目标为 main 的 pull_request 事件产生 `validate-foundation`，以该 check run 证明首次落地入口存在。两个原生工作流启用了 `paths`，文档改动会跳过。将这两个名称设置成全量必过会造成与其路径无关的 PR 等不到报告，相关改动由审查时核对本 PR 对应的成功运行。[GitHub 路径过滤对必过检查的影响](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/skip-workflow-runs)

## 待明确授权的最小设置

推荐保留私有仓库。所有者先确认现有账号套餐。若当前不支持个人私有仓库的 Ruleset，保留私有的可用方案为 GitHub Pro，涉及周期费用，需另行确认。套餐具备能力后，由所有者在仓库 Settings → Rules → Rulesets 配置一条分支规则。连接器仍能读内容和 CI，管理端点的限制以所有者页面或获准的管理连接核验。[GitHub Ruleset 套餐与权限](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets)

| 设置 | 拟用值 | 影响 |
|---|---|---|
| Ruleset 名称与范围 | `main-governance`，状态 Active，Include by pattern 为 `main`，Bypass list 为空 | 规则只匹配现有主分支，管理员和集成受同一门禁约束 |
| Require a pull request before merging | 开启，审批数 1，Dismiss stale pull request approvals when new commits are pushed 开启 | 有写权限的非作者批准后才能进入合并，新提交需要刷新审批 |
| Require status checks to pass | 开启，选择 `validate-foundation`，预期来源 GitHub Actions | main 变更缺少或失败的有效检查会阻止合并 |
| Restrict deletions 和 Block force pushes | 开启 | 保护主分支历史 |
| 普通合并方式 | 保留现有 merge commit、squash、rebase，auto merge 关闭 | 现有获授权人员仍按任务完成审查后逐次处理合并 |

审批数量、检查名称和目标分支均属于此次拟议授权范围。一个已获仓库写权限的非作者可以担任独立审查者。若现有参与人权限不足，先提交最小权限调整以供所有者批准。[创建 GitHub Ruleset](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/creating-rulesets-for-a-repository)

启用后复核规则处于 Active 且命中 `main`。在真实 PR 页面核对缺少检查或批准时显示阻止合并，并在实际 head SHA 的检查通过和独立批准后确认门禁就绪。通过同配置的隔离保护分支实测直接推送拒绝需要明确授权其新增规则范围。对 `main` 维持项目的直接推送禁令，合并按独立授权办理。
