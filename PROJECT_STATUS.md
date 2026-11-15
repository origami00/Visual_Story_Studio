# Visual Story Studio 项目状态

2026-11-15 当前任务为 FND-007，由 A01 协调、F01 主责、G01 待审。治理门禁状态为 `blocked`，隔离验证交付为 `review`。实施依据见[统一路线图](docs/development/UNIFIED_DEVELOPMENT_ARCHITECTURE_V1.md)。

## FND-007 治理核验与 FND-010 准备

GitHub 返回 `main.protected=false` 和必过检查关闭。保护详情报告连接器权限 403，ruleset 报告私有仓库套餐限制。已实际验证独立 Worktree、推送、草稿 PR 与 CI。GitHub Actions 的 `validate-foundation` 是拟要求的通用检查。[治理方案](docs/development/FND007_GOVERNANCE_PLAN.md) · [Draft PR #8](https://github.com/origami00/Visual_Story_Studio/pull/8)

FND-010 仍等待 FND-007 门禁与 FND-006 独立审查处置。已有两个互不重叠的任务包，尚未派发。FND-011 保持独立 QA 与人工验收。[试运行准备](docs/development/FND010_PILOT_PLAN.md) · [开发报告](docs/development/reports/2026-11-15-fnd007-development-report.md)

## FND-009 Windows 环境隔离

Development、Staging、Production 已在 Foundation 隔离层绑定不同的 Windows 应用身份和各自目录。Windows 本机和 CI 的 6 项合成集成测试通过。配置、SQLite、日志、资产的 48 次跨环境请求均被拒绝，拒绝后的本环境数据通过重读核验。[隔离规范](docs/development/ENVIRONMENT_ISOLATION.md) · [开发报告](docs/development/reports/2026-11-15-fnd009-development-report.md) · [Draft PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7)

## FND-006 云端交付演练

现有 `Visual_Story_Studio` 云环境读取仓库并从 `foundation/bootstrap` 提交独立分支。唯一成果为云端交付演练手册。云端通过已有 GitHub 连接器创建草稿，Windows CI 和本地复验均绑定提交 `689b793`。GitHub 独立审查待完成。[Draft PR #5](https://github.com/origami00/Visual_Story_Studio/pull/5) · [Windows CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43695570227) · [开发报告](docs/development/reports/2026-11-15-fnd006-development-report.md)

## FND-003-DEPLOY 岗位配置

基于 PR #3 的已验证提交，在独立 `codex/fnd003-deploy` 工作树部署仓库级角色配置，提交 [Draft PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4)。Codex 已发现全部 30 个岗位及其模型/推理档位。A01 真实启动后读取任务板；A03、D01、H01 分别完成代表任务，G01 做了内部独立审查；见[部署状态](docs/development/AGENT_DEPLOYMENT_STATUS.md)和[本轮报告](docs/development/reports/2026-11-15-fnd003-development-report.md)。

新会话默认只读；岗位继承父会话权限。受控验证禁用连接器，原生只读探针拒绝创建合成文件。30 岗位可发现不代表 30 个已运行、六并发已经实测或 FND-010/011 已验收。

## FND-005 后续验证

2026-11-15 本轮 FND-005 默认 debug 技术验证已完成，状态 **review**，交付 [Draft PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3)。[本轮报告](docs/development/reports/2026-11-15-fnd005-development-report.md) 记录 PATH 初始化、默认 debug/PDB、精确依赖锁、SQLite Online Backup、本地 Tauri 构建和真实 UI/IPC/退出证据。

本地 Tauri debug 构建 exit 0，启动 7.36 秒，实际界面显示 Rust 的 PID 282824 回执，正常关闭 exit 0；Windows 原生 CI 43687325835 成功。历史链接等待未复现，不虚构根因修复；已运行 Codex 父进程仍需统一初始化入口或正常重启继承环境。Release/安装包/签名和完整 Foundation 未验收。以下 INT-001 快照作为前轮历史保留。

本轮交付已提交 [Draft PR #2](https://github.com/origami00/Visual_Story_Studio/pull/2)。[DevelopmentReport](docs/development/reports/2026-11-15-development-report.md) 与 JSON 记录 A–G、内部独立审查及证据；实现 SHA b1113e4 的 Windows CI 已成功，最新报告提交检查以 PR 当前 HEAD 为准。

## 三条主线

| 主线 | 状态 | 当前事实 | 下一门槛 |
|---|---|---|---|
| A 主应用 | in_progress | P0-01 accepted；P0-02 仅有资料空间固定基线验证。仓库尚无主应用、Rust 服务、全局 DDL | FND-011 + 工具链审计/锁定 → MigrationRunner |
| B 开发驾驶舱 | proposed | 完整设计 V1.0；本轮建立过渡证据导出，不是已运行 Web 服务 | DDP-00 详细设计/独立审查 → DDP-01 |
| C 多智能体研发 | in_progress | FND-003-DEPLOY、FND-006 与 FND-009 为 review。FND-007 完成隔离流程验证，主分支门禁仍为 blocked | 实施并验证分支治理，完成已交付事项的独立审查 |

## Git 与质量快照

本轮起点为 `foundation/bootstrap` 的 `9868b68`，保留原工作区未跟踪文件 `error.log`。远端默认分支 `main` 为 `80bf79b`。PR #1 至 #7 的 base、head、CI 和 GitHub 审查状态见本轮报告。PR #7 的 head 仍为 `70d8b6f`，继续引用同 SHA 的 Windows 和 CI 证据。

[Foundation PR #1](https://github.com/origami00/Visual_Story_Studio/pull/1) 为 draft，未合并，独立 review 列表为空。最新 [PR CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403) 和 [push CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682054281) 成功；范围仅 Foundation 静态验证。GitHub main 分支返回 protected=false；保护详情 integration 403，rulesets 返回私有仓库套餐限制。FND-007 blocked，不宣称强制门禁就绪。

## 决策与风险

- 用户本轮明确保留四模型分工，不重开模型选型；覆盖启动指令中的历史待测描述。
- ADR-007/008 revision_subjects、ADR-009 command_receipts 均已批准；本轮不重新决策。
- ADR-010 已获用户明确批准：每份 Document 属于一个 Work，可独立于骨架。旧 SQL 的 NULL 例外由版本化澄清覆盖，相关实现尚未执行。
- 67/67、22 表/64 触发器/53 显式索引是 P0+D10 002/003 的历史报告，本轮未重跑，不等于全局数据库或 Rust 就绪。
- Foundation 未正式验收。当前并行工作是隔离取证/辅助工程，不等于 FND-010 accepted。
- FND-005-R1 实测与源码覆盖报告在 docs/development/audits；本轮报告在 docs/development/reports。
- 本轮记录在 `F:/VSS-Worktrees/fnd007-governance` 的 `codex/fnd007-governance` 分支。FND-009 与 FND-006 的复验工作树单独保留。
