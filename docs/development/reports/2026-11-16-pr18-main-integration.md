# Visual Story Studio DDP-00 主干整合 DevelopmentReport

## A. 本轮概览

- 日期 2026-11-16（Asia/Shanghai）。DDP-00 主责 A02，F01 执行 Git 与 CI，G01 独立审查。任务状态 `review`，DDP-D01 至 DDP-D07 为 `proposed`。
- 将 PR #18 接续到已合入 #16 的当前 `main`，保留原设计内容、带日期的历史证据、已批准治理和原提交历史。

## B. 开发成果

- 协调统一任务板、Foundation 任务板、项目状态与接续文档。主干保留 FND-007 `accepted`，记录 FND-006 的 #16 合入事实。FND-010/011 的前置与验收保持各自范围。
- 四份设计和首次 DDP-00 报告保留原 Git blob。现行单人治理文件保持 main 的内容。本次来源复核和当前状态在此报告单独记录。
- 候选建设范围为文档与设计。主应用和驾驶舱继续按各自依赖准入。

## C. Git 变更

| 项目 | 记录 |
|---|---|
| 当前主干 | `1f35134d7f83370a8eb7f44808b402a9541a80ff`，即 [PR #16](https://github.com/origami00/Visual_Story_Studio/pull/16) 的合并提交 |
| 原 PR #18 head | `2c369b90ae5a4e3ec6c06355d3474ea7c8e89991` |
| 目标分支 | `codex/fnd006-handoff-recovery-20261116` → `main` |
| 来源分支与工作树 | `codex/ddp00-detailed-design-20261116`，`F:/VSS-Worktrees/ddp00-main-sync-20261116` |
| 复核证据 | [完整差异](https://github.com/origami00/Visual_Story_Studio/pull/18/files) · [同 head检查](https://github.com/origami00/Visual_Story_Studio/pull/18/checks) |

- 在独立工作树整合两个父提交，保留 #18 原提交历史并快进到原来源分支。发布 head、准确 base 与运行链接在 PR 正文和路线图回读。

## D. 质量验证

| 当前来源 | 回读版本 | 使用范围 |
|---|---|---|
| [Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43) | 序号 4 | 可见事件、SSE、API、权限、验收与决策基线 |
| [统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d) | 序号 38 | G1、DDP-00/01 依赖、FND-007 accepted、FND-006 合入、DDP-00 review、FND-010/011 既有前置 |
| [已批准单人治理](https://chatgpt.com/space/page_6af9da7a134c819180d21f22615b0ee5) | 序号 5 | required_approving_review_count = 0、所有者指定完整 head 授权、独立 QA 与 CI |
| [架构与工程决策索引](../ARCHITECTURE_DECISION_INDEX.md) | 当前 main | Dashboard 已批准设计基线与统一治理索引 |

- 决策索引汇总 `DDP-ADR-001..010`。本轮核对 V1.0 可见条款及正式治理、准入规则。资料空间列出的 28 个页面中没有单独的 DDP-ADR 条目，当前 DDP-D01..07 以候选记录供后续裁决。

| 复核项 | 对照 | 候选证据 |
|---|---|---|
| SSE 已应用游标 | V1.0 的重连、Last-Event-ID 与重取快照 | API 与 UI §4。缓存和已应用游标同一 IndexedDB 事务。首次 after=H，重连只发持久化的 Last-Event-ID |
| 数据代次与权限范围 | V1.0 的权限、快照及实时续传 | API 与 UI §4。data_generation 与 scope_binding 随连接回传，服务重算权限范围，区分 410、401、403 |
| 环境凭据隔离 | V1.0 的回环边界与对象级授权 | 安全 §1。短期内存 Authorization、精确 origin 和服务端 audience。RFC 6265 第 8.5 节说明端口不隔离 cookie |
| 事件与投影事务 | V1.0 的幂等、事务写入及可重放 | 数据与事件 §§3–4。事件、投影、证据与检查点同一事务，提交后通知 SSE |
| A–G 来源 | V1.0 的每轮报告、现行 INT-002 导出器与已批准治理 | 数据与事件 §6。schema/原包哈希、operator_declaration 归因、空测试/心跳、cutoff 与 revision 保留 |
| 工程准入 | 路线图 G1、DDP-00/01 与 P0-02 | 架构 §7。DDP-01 等 DDP-00 审查和 G1。主应用按自身 SQL/manifest、兼容性和 G1 准入 |

| 实际执行 | 结果 |
|---|---|
| `git fetch --no-tags origin`、`git ls-remote --symref` 与 GitHub 回读 | 退出 0。确认 #16 已合入、当前 main、原 #18 head/目标及历史检查 |
| `git merge --no-commit --no-ff <main SHA>` | 退出 1，复现四处文档冲突。协调后无未合并条目，`git diff --cached --check` 退出 0 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1` | 退出 0。Foundation、8 个必需文件、30 岗位及 Windows 原生/无 Docker 约束 |
| `pwsh -NoProfile -File tests/development/test-session-evidence.ps1` | 退出 0。合成 Git 现场、只读命令证据与拒绝场景 |
| `python -B tests/development/test-codex-agent-config.py` | 退出 0。30 份岗位配置、9 个部门、模型推理档位及项目默认值 |
| `python -X utf8 -B -（设计静态核对）` | 退出 0。四份 UTF-8、19 个相对链接、39 个既有方法与路径、7 个 proposed 项及 INT-002 导出契约 |
| [原 head 的 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43798271538/job/133072029802) | `2c369b90ae5a4e3ec6c06355d3474ea7c8e89991` 的历史成功记录，归档在原 SHA |
| [当前 PR 检查](https://github.com/origami00/Visual_Story_Studio/pull/18/checks) | 核对本轮临时合并引用、head 和 main 基线。Foundation、会话证据和岗位配置的最终 job 证据绑定于 PR 正文与路线图 |

- G01 独立审查四份设计和上述现行来源，按用户指定的语义范围核对。主干整合保留原设计，最终候选的 Git 与 CI 证据以发布后的 PR 正文与路线图回读为准。
- 本次验证范围为设计和来源、Git 整合、静态检查及现有合成夹具。运行时、SSE 服务、E2E、性能、实际安全测试、部署兼容和生产迁移均留待各自实施与验收。

## E. 项目进度

| 项目 | 状态 | 当前依据 |
|---|---|---|
| DDP-00 | review | 四份详细设计，按当前 head 独立复核与 CI |
| DDP-D01..07 | proposed | 未裁决选项按架构文档保留 |
| DDP-01 | proposed | DDP-00 审查与 G1 双前置 |
| FND-006 | review | PR #16 已合入，原云端与 Windows 同 SHA 证据保留 |
| FND-007 | accepted | 已批准单人治理与主干规则 |
| FND-010 / FND-011 | blocked | 各自既有试运行、独立 QA 与仓库所有者正式验收条件继续执行 |

## F. 风险和问题

- 尚待裁决项目为 `DDP-D01` 标识映射、`DDP-D02` 事件别名、`DDP-D03` 全量快照参数与水位、`DDP-D04` 三环境身份与端口、`DDP-D05` 认证引导与短期凭据、`DDP-D06` 热窗口及长期保留、`DDP-D07` 进度权重。依赖组合兼容和 bootstrap 实现仍待各自审查。
- 合入前可将 PR #18 转回草稿或关闭。原 head 作为父提交保留，可从它新建分支复查。获准合入后如需回滚，通过独立 revert PR 撤销 #18 在 main 上的合并提交，并重跑适用 CI。

## G. 下一步

1. 所有者复核 [PR #18 完整差异](https://github.com/origami00/Visual_Story_Studio/pull/18/files)、完整 head 与同 head 检查，单独授权后再执行合并及回读。
2. 按适用权限和准入条件继续 DDP-D01..07 裁决、G1 和各自的兼容审计。FND-010/011 分别核验。
