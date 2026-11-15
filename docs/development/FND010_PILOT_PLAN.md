# FND-010 小规模并行试运行准备

2026-11-15 由 A01 协调，G05 负责独立 QA，当前为 `blocked`。两份既有任务包继续待派发，执行和计时从依赖放行后的实际启动开始。

| 任务板依赖 | 本轮核对 | 启动需要 |
|---|---|---|
| FND-004 | `accepted`，已批准四模型分工 | 沿用现有岗位配置 |
| FND-006 | `review`，A02 已复核云端 PR #5、同 SHA 的 CI 与 Windows 复验证据及 PR #6 | 有写权限的非作者完成当前 head 的 GitHub 审查。[A02 审查](reviews/2026-11-15-fnd006-a02-review.md) |
| FND-007 | `validation`，main 规则已 Active，PR #1 的必过 CI 成功且 0/1 批准阻止合并 | [G01 已复核已有证据](reviews/2026-11-15-fnd007-g01-review.md)。待同一 head 的有效独立批准和 CI 门禁均得到回读。 |
| FND-008 | `accepted`，Foundation 基础 CI 已有成功运行 | 为试运行中的每个 PR 核对实际 head 上的适用检查 |

FND-009 已有合成实验与 PR #7，维持 `review`。FND-011 仍等待诸项前置、独立 QA 及人工验收。参与账号与角色以项目现有批准为准。[统一任务板](../../DEVELOPMENT_TASK_BOARD.md) · [治理核验与配置方案](FND007_GOVERNANCE_PLAN.md)

## 待派发任务

两项任务使用同一个经过批准的基线分支和固定 SHA，各开自己的工作树。A01 在实际启动前记录基线及两个 checkout 的干净状态。

| 任务 | 主责 | 独立 QA | 允许改动 | 分支与工作树 | 验收 |
|---|---|---|---|---|---|
| FND-010-A | H01 | G05 | `README.md` | `codex/fnd010-a-readme`，`F:/VSS-Worktrees/fnd010-a-readme` | 增加指向已有 `docs/development/ENVIRONMENT_ISOLATION.md` 的入口，本地核对链接真实存在和 `git diff --check` |
| FND-010-B | F01 | G05 | `scripts/validate-foundation.ps1` | `codex/fnd010-b-validator`，`F:/VSS-Worktrees/fnd010-b-validator` | 从脚本位置确定仓库根。在仓库根和其父目录用 `pwsh -NoProfile -File <脚本绝对路径>` 各运行一次并退出 0，保留原有文件检查和岗位数语义 |

PR #8 上轮从工作树父目录调用 validator，因相对路径找不到必需文件而退出 1，作为 FND-010-B 的改动前证据。本轮以 `10ce2f2` 检查三个已跟踪输入 `README.md`、`docs/development/ENVIRONMENT_ISOLATION.md`、`scripts/validate-foundation.ps1`，确认任务 A 的目标文档存在，任务 B 的脚本仍从当前目录解析相对路径，文件范围无交集。未创建两项任务的分支或工作树。

放行后由 A01 先确认实际集成基线的三个输入、父 PR 状态和同 SHA 的 CI，再把同一固定 SHA 交给 H01 和 F01。当前作为准备证据的 `10ce2f2` 仅是 PR #8 的草稿快照。

## 时间、证据与失败接管

1. 由 A01 同轮启动两个会话，以工具实际 UTC 开始和结束时刻核实重叠。记录会话 ID、主责、工作树、分支和基线 SHA。
2. 每个任务分别提供真实 diff 路径、验证命令与退出码、提交 SHA、独立草稿 PR 和该 head 的 CI。两份 PR 可以并行审查。进入合并阶段按目标分支上的生效规则和授权执行。
3. 由 G05 在独立的只读上下文复核两个 diff、前后行为和 CI。若进入 GitHub 正式批准，由仓库有权限的非作者提交。保存对同一 head 的 review 链接。
4. FND-010-B 可在试运行中保留一次受控的本地失败记录，按负责人交接。A01 先让上一执行者结束写入，保存任务、命令与错误、SHA、状态和日志，再指定接管者。接管者核对差异并继续在该任务允许路径内修复或复验，保存接管前后两组证据。
5. 验收时检查实际工作时间有重叠、文件范围互斥、两份 PR/CI 与独立 QA 可核验、失败有归属和接手过程。当前准备阶段没有试运行会话或实际并行时长。
