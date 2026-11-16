# Visual Story Studio FND-011 Foundation 验收包

日期为 2026-11-16（Asia/Shanghai）。A01 汇总，G05 汇总独立 QA，G01 复核规范、角色与隔离，F03 复核 Windows 工具链。仓库所有者负责最终验收。审查基线是已完成三次授权合并后的 `main` [`189c869a3ce8742a634c3d3571935a99da61acf2`](https://github.com/origami00/Visual_Story_Studio/commit/189c869a3ce8742a634c3d3571935a99da61acf2)。

**FND-011 当前为 `blocked`，验收材料已整理。** 本轮独立复核在 Foundation 工程范围内没有提出须先补做的工程阻断。仍处于 `review` 的 FND-002、003、003-DEPLOY、005、009 及最终 G1 放行交所有者确认。退出条件按 [WebCoding Foundation 基线第 7 节](WEBCODING_FOUNDATION_BASELINE.md#7-foundation-退出条件)和[资料空间统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)。

## 九项退出条件

| 条件 | 核验结果与覆盖范围 | 验收状态 |
|---|---|---|
| 1. 协作规范、岗位注册表、公共指令提交并审核 | `AGENTS.md`、Git 工作流、岗位表和派发协议均已合入。G01 在固定基线复核唯一主责、只读审查、独立 worktree、真实证据和所有者合并授权。[现行指令](https://github.com/origami00/Visual_Story_Studio/blob/189c869a3ce8742a634c3d3571935a99da61acf2/AGENTS.md) · [派发协议](AGENT_TASK_PROTOCOL.md) | 技术证据齐备。FND-002、003 待所有者确认。 |
| 2. 30 岗位与模型可用性 | 静态实测 30 岗位、9 部门、模型/档位和默认值一致。原可信工作树发现 30 岗位，代表样本覆盖 5 岗、6 会话。G01 复算当前 Git blob，6/6 配置哈希吻合。原拒写探针读取退出 0、合成写入退出 29。FND-004 的四模型决定继续有效。[部署状态](AGENT_DEPLOYMENT_STATUS.md) · [运行收据](reports/2026-11-15-fnd003-agent-runtime.json) | 技术证据齐备。FND-003-DEPLOY 待所有者确认。 |
| 3. 本地 Windows 环境审计 | PATH、MSVC x64、默认 debug/PDB、实际 Tauri debug UI/IPC/退出、合成 SQLite WAL/Online Backup 均有对应证据。F03 本轮在 PowerShell 7.6.9 和 Windows PowerShell 5.1 复跑 PATH，均退出 0。历史 Tauri 启动和 SQLite 测试证据匹配未漂移的源文件。[原生审计](FND005_NATIVE_VALIDATION.md) · [#3 原生 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43801864715/job/133083767929) | 技术证据覆盖 Foundation。FND-005 待所有者确认。 |
| 4. Codex Cloud 仓库访问及执行 | 云端分支与 Windows 分离工作树同为 `689b7931663c51d763e8b22c353e2f1bc24769fb`，A02 复核、原始 CI、#16 主干验收回执均可追溯。[PR #16](https://github.com/origami00/Visual_Story_Studio/pull/16) · [原复验](reports/2026-11-15-fnd006-development-report.json) | FND-006 accepted。 |
| 5. Git、PR 与 Worktree 演练 | Ruleset 27316392 为 active，审批数 0，保留 PR、Actions `validate-foundation`、删除和非快进保护，bypass 为空。经真实并行工作树与三次授权 merge commit 回读。[PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17) · [线上规则](https://github.com/origami00/Visual_Story_Studio/rules/27316392) | FND-007 accepted。 |
| 6. 无 Docker 的实际工程 CI | #14 push、#15 PR 的历史 Windows runs 成功。三个新主干提交分别手动运行 Foundation 校验、会话证据收集器、岗位配置检查，均通过。[本轮最终 Foundation CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43826531532/job/133161596865) | FND-008 accepted。 |
| 7. 环境隔离与秘密管理策略 | 三环境原生复跑 6 项全部通过，24 次所属环境写入、12 次重启读回、48 次跨环境请求拒绝。秘密管理单独做策略与跟踪树静态检查，见下节。[原生复跑](https://github.com/origami00/Visual_Story_Studio/actions/runs/43826818530/job/133162516627) · [隔离规范](ENVIRONMENT_ISOLATION.md) | 基线隔离与策略证据齐备。FND-009 待所有者确认。 |
| 8. 多智能体并行试运行通过独立 QA | 同一基线、两个独立工作树、各一文件、实际重叠约 8.185 秒。失败交接、路径回修、每个 PR/head CI、G05 复核和所有者接受均有凭证。[FND-010 原始 A–G](reports/2026-11-16-fnd010-development-report.md) | FND-010 accepted。 |
| 9. Foundation 审计与验收报告 | 本包及本轮 A–G 已汇总 G05、G01、F03 的独立结论。所有者确认栏见下文。[本轮 A–G](reports/2026-11-16-fnd011-prep-development-report.md) | 材料已准备，FND-011 待所有者批准。 |

## FND-001 至 FND-010 交付索引

| 任务 | 当前状态 | 固定交付、验证与确认依据 |
|---|---|---|
| FND-001 | accepted | 初始仓库审计基线 `80bf79b`，审计文档提交 [`60f1b53`](https://github.com/origami00/Visual_Story_Studio/commit/60f1b53cb8ccdbf3093afedfd26b7ef3ddf26bf0)，原审计随 Foundation bootstrap 编写，主干首父记录为 [PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17) 的合并提交 `8d5ef95`。本轮 G01 复核证据，沿用任务板已有验收。[原审计](FOUNDATION_REPOSITORY_AUDIT.md) · [PR #1](https://github.com/origami00/Visual_Story_Studio/pull/1) |
| FND-002 | review | 原公共指令提交 `f0762ba`，现行治理修订 `1150275`。固定版的 G01 复核完成，Foundation CI 运行校验必需文件。本次待确认公共指令的任务验收。[现行 AGENTS](https://github.com/origami00/Visual_Story_Studio/blob/189c869a3ce8742a634c3d3571935a99da61acf2/AGENTS.md) · [PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17) |
| FND-003 | review | 岗位初始注册 `3cb7191`、当前注册表最近变更 `b3c1e98`。G01 和 G05 本轮静态复验退出 0，CI 同步验证 30 唯一岗位与 9 部门。所有者待确认岗位表。[注册表](AGENT_ROSTER.md) |
| FND-003-DEPLOY | review | PR #4 head `a6cbc108`、合并 `8757984`。G01 原审查覆盖 `b3c1e98`，本轮复核现有 Git blob、6 个会话哈希及只读探针来源。样本中保留 A03 缺少完成事件、H01 首次 UTF-8 读取失败后重试的事实。[PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4) · [#4 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43810951562) · [原 G01 复核](reviews/2026-11-15-fnd003-g01-review.md) |
| FND-004 | accepted | 四模型分工与档位以现有用户决定、注册表和模型矩阵为准。静态映射复验通过，沿用已验收结果。[模型矩阵](MODEL_VALIDATION_MATRIX.md) |
| FND-005 | review | PR #3 head `376761699d7363cccb15e2d276f948e105f38e1d`、合并 `337d323`。现有原生输入与历史证据吻合，G01 原审查和本次 F03 复核均有记录。所有者待确认 Windows x64 工程范围。[G01 审查](reviews/2026-11-15-fnd005-review.md) · [PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3) · [原生 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43801864715/job/133083767929) |
| FND-006 | accepted | PR #16 合并 `1f35134`，原云端与 Windows 同 SHA、A02 复核和所有者验收继续生效。原 PR 与 #16 合并后 CI 均成功。[验收记录](https://github.com/origami00/Visual_Story_Studio/pull/16) |
| FND-007 | accepted | PR #17 head `1150275`、合并 `8d5ef95`。所有者验收及 G01 治理复核证据沿用，本轮实际读回保护并按指定 head 合入三份 PR。[PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17) · [线上规则](https://github.com/origami00/Visual_Story_Studio/rules/27316392) |
| FND-008 | accepted | 工作流初始提交 `1a93bf8`。两次历史成功均绑定 `5b417800c46bd4fe8f4c68a4bf313a0e1f4dfbab`，任务板保存所有者确认。G05 核对当前工作流和新执行结果。[push](https://github.com/origami00/Visual_Story_Studio/actions/runs/43636964518) · [PR](https://github.com/origami00/Visual_Story_Studio/actions/runs/43636969747) |
| FND-009 | review | PR #7 head `e46e987`、合并 `d0afe9e`。G01 新复核隔离模块、规则及原始收据，代码和工作流至最终主干零差异。最终 SHA 的独立原生 CI 通过。范围待所有者确认。[PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7) · [最新原生 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43826818530/job/133162516627) |
| FND-010 | accepted | #19 `7acb58f`、#20 `19d29d1`、#21 `189c869`。G05 原试运行复核和本轮复核均已记录。2026-11-16 所有者明确通过。[验收同步](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d) · [试运行报告](reports/2026-11-16-fnd010-development-report.md) |

## 秘密策略与运行边界

[公共指令](https://github.com/origami00/Visual_Story_Studio/blob/189c869a3ce8742a634c3d3571935a99da61acf2/AGENTS.md)禁止将凭据和本地数据提交到仓库，[部署手册](CODEX_AGENT_DEPLOYMENT_GUIDE.md)限制 Agent 接触与记录范围，[统一架构](UNIFIED_DEVELOPMENT_ARCHITECTURE_V1.md)规定使用 Windows 安全存储并排除采集。固定主干的三个工作流均声明 `contents: read`。A01 对固定跟踪树做了敏感文件名与有限常见凭据格式检查，两类命中均为 0。检查只输出匹配文件名。合成路径检查发现根 `.gitignore` 主要覆盖 Rust 输出，`.env`、SQLite、日志和密钥示例路径未被根规则忽略。当前依赖入库政策和审查，忽略规则覆盖是后续加固项。

隔离原生复跑只使用合成环境。当前权限证据覆盖已记录的只读父会话与合成拒写。Windows ACL、真实项目迁移、产品凭据生命周期、正式安装和签名按各自产品或发布验收。此次秘密策略检查范围为既有规则、工作流权限和指定提交的有限匹配检查。

## 所有者验收清单

- [ ] **FND-002** 接收主干上的公共协作指令、任务边界、所有者复核与合并约定。
- [ ] **FND-003 与 FND-003-DEPLOY** 接收 30 岗位、9 部门、平台可发现性及样本权限证据。历史运行范围是 5 个岗位、6 次会话。本轮静态复核确认 6 份会话的配置哈希仍与当前 Git blob 一致。执行容量和其他岗位的专项运行由其实际任务检验。
- [ ] **FND-005** 接收 Windows x64 原生开发审计、默认 debug/PDB、隔离 Tauri debug 和合成 SQLite 备份恢复证据。F03 本轮复跑两版 PowerShell 的 PATH 测试均通过。早期约 65 秒等待的根因仍未知。
- [ ] **FND-009** 接收三环境的 Foundation 进程身份及存储隔离，以及本包所列秘密管理策略静态检查的覆盖范围。原生 CI 运行于本包基线，测试数据为合成夹具。正式应用的系统级 ACL、安装和凭据轮换属于后续验收。
- [ ] **FND-011 / G1** 核对本包范围、九项退出条件与独立技术复核后，明确批准 `189c869a3ce8742a634c3d3571935a99da61acf2` 的 Foundation 验收与 G1 放行。已有 FND-001、004、006、007、008、010 的 accepted 记录继续沿用。

## G1 放行后

- **主应用最高优先级为 P0-02。** B01 先恢复可追溯的 P0、002/003 SQL、测试与原始/恢复 manifest，记录原始字节的 SHA-256。该取证可在 G1 前开展。G1 获批且源码和兼容性证据齐备后，B03 主责、G02 审查，按 MigrationRunner V0.1 的 MR-01..14 实施及验证。[P0-02 接续包](https://chatgpt.com/space/page_82b82645ff5c8191bbf6902a393295b7) · [MigrationRunner 契约](https://chatgpt.com/space/page_a6ad739903f4819191623614a8bd9e9c)
- **驾驶舱最高优先级实现为 DDP-01。** G1 放行且 DDP-00 的设计审查与依赖收敛后，由 B02/G02 承接独立状态库和迁移。DDP-00 当前为 `review`，DDP-D01..07 仍为 `proposed`。[DDP-00 交付](dashboard/DDP-00-ARCHITECTURE.md) · [PR #18](https://github.com/origami00/Visual_Story_Studio/pull/18)
