# Codex Agent 部署状态

**任务：** FND-003-DEPLOY；**唯一主责：** A01；**独立审查：** G01；**状态：** accepted（2026-11-16 所有者按 Foundation 范围验收）

**客户端：** 随桌面端安装的 Codex CLI 0.169.0-alpha.11.1，Windows x64

[原验收范围](FND011_ACCEPTANCE_PACKAGE.md) · [本轮回执](reports/2026-11-16-g1-acceptance-development-report.md)

## 2026-11-18 六模型路由决策修订

用户确认六模型池保留：GPT-6.2 Astra、GPT-6 Astra、GPT-6.2 Sol、GPT-6.1 Sol、GPT-6.1 Terra、GPT-6 Luna。用户进一步明确：GPT-6 Astra 与 GPT-6.1 Sol 的实际编程能力高于对应 GPT-6.2 型号；GPT-6 Astra 综合价格更高。因此不得把版本较新等同于编程能力更强，也不得把旧模型简单视为低级/备用模型。

当前岗位默认值调整：Astra 架构岗位及全部前端设计岗位默认 GPT-6.2 Astra；Sol 工程岗位由 GPT-6.1 Sol 与 GPT-6.2 Sol 双主力分担；Terra/Luna 继续保留专业模型身份。GPT-6 Astra 保留为高能力但高综合价格的编程专项模型，仅在高难度、高影响、关键代码重构或常规模型反复失败且预期收益足以抵消成本时调用。GPT-6.2 Sol 与 GPT-6.1 Sol 共同承担主力编码工作，按模块与任务特征并行分流；不得将 GPT-6.2 Sol 降为备用模型。

任务路由：普通编码、Rust/React、DDL、API、测试和常规修复由 GPT-6.1 Sol 与 GPT-6.2 Sol 共同承担，按模块依赖、任务特征和并行工作区分配；用户已观察到 GPT-6.1 Sol 编程表现更强的任务类型优先分配给它，但 GPT-6.2 Sol 仍须持续承接大量独立工程任务；复杂系统设计、跨模块推理、需求拆解和关键不变量优先 GPT-6.2 Astra；Visual Story Studio 的全部前端设计（D01、D04、I01、I02、I03）统一交给 GPT-6.2 Astra；前端功能实现继续由 GPT-6.1 Sol / GPT-6.2 Sol 按岗位分工；GPT-6.1 Terra 保留为专业视觉模型，但不再负责 VSS 前端设计主责；复杂高价值代码实现可按成本收益调用 GPT-6 Astra；文档/DevOps 辅助使用 GPT-6 Luna。复杂度升级、成本例外及模型选择理由应记录；所有模型仍受同一 QA、权限、PR/CI 和所有者复核门禁约束。

当前 15 个 Sol 工程岗位 TOML 按 8/7 双主力分配：GPT-6.1 Sol 负责 B02、C02、D02、E01、F03、G03、G04、G05；GPT-6.2 Sol 负责 B03、B04、C04、D03、E02、E03、G02。两者均承担实质性实现、测试、集成和调试工作。12 个 Astra 岗位默认 GPT-6.2 Astra，包括原有 7 个架构/审查岗位，以及 D01、D04、I01、I02、I03 五个前端设计岗位。GPT-6 Astra 仍为高成本编程专项调用。GPT-6.2 两个模型 ID 的实时 Codex 可用性及代表 Agent 启动仍待桌面端验证。历史部署表保留 2026-11-15 当时模型 ID，不回写历史记录。

## 2026-11-15 初始部署样本

**工作树：** `F:/VSS-Worktrees/fnd003-deploy`，分支 `codex/fnd003-deploy`

30 份配置已通过静态校验，实际客户端在受信任工作树声明 30 个角色和对应模型/档位，未受信任工作树未声明任何项目角色。分批顺序为 A01 真实启动 → A02/A03（3）→ B01/C01/D01（6）→ G01/G05（8）→ 其余（30）。每个括号为发现在册数量。

| 岗位 | Codex 名称 | 模型 | 档位 | 解析及发现 | 实际会话 |
|---|---|---|---|---|---|
| A01 | `vss_a01` | `gpt-6-astra` | `high` | 通过 | 已启动；任务板与分支治理 |
| A02 | `vss_a02` | `gpt-6-astra` | `high` | 通过 | 未启动 |
| A03 | `vss_a03` | `gpt-6.1-terra` | `medium` | 通过 | 已启动；README 与验收范围 |
| B01 | `vss_b01` | `gpt-6-astra` | `high` | 通过 | 未启动 |
| B02 | `vss_b02` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| B03 | `vss_b03` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| B04 | `vss_b04` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| C01 | `vss_c01` | `gpt-6-astra` | `high` | 通过 | 未启动 |
| C02 | `vss_c02` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| C03 | `vss_c03` | `gpt-6-astra` | `high` | 通过 | 未启动 |
| C04 | `vss_c04` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| D01 | `vss_d01` | `gpt-6.1-sol` | `medium` | 通过 | 已启动；主应用/驾驶舱接口边界 |
| D02 | `vss_d02` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| D03 | `vss_d03` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| D04 | `vss_d04` | `gpt-6.1-terra` | `medium` | 通过 | 未启动 |
| E01 | `vss_e01` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| E02 | `vss_e02` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| E03 | `vss_e03` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| F01 | `vss_f01` | `gpt-6-luna` | `low` | 通过 | 未启动 |
| F02 | `vss_f02` | `gpt-6-astra` | `high` | 通过 | 未启动 |
| F03 | `vss_f03` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| G01 | `vss_g01` | `gpt-6-astra` | `high` | 通过 | 已启动；独立复核实现提交 |
| G02 | `vss_g02` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| G03 | `vss_g03` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| G04 | `vss_g04` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| G05 | `vss_g05` | `gpt-6.1-sol` | `medium` | 通过 | 未启动 |
| H01 | `vss_h01` | `gpt-6-luna` | `low` | 通过 | 已启动；UTF-8 重试后读取派发协议 |
| I01 | `vss_i01` | `gpt-6.1-terra` | `medium` | 通过 | 未启动 |
| I02 | `vss_i02` | `gpt-6.1-terra` | `medium` | 通过 | 未启动 |
| I03 | `vss_i03` | `gpt-6.1-terra` | `medium` | 通过 | 未启动 |

代表角色启动通过桌面随附 CLI，App Server 单独核对默认权限及指令源。A01 真实读取任务板并按继承指令报告分支与 PR 规则；H01 首次启动成功、读文本结果受 PowerShell 输出编码影响，第二次使用 UTF-8 读取后完成。其他岗位的运行能力、并发上限、真实文件写入和云端派发未据此验收。

2026-11-15 的部署样本中，5 个不同岗位实际启动，共 6 次会话（含 H01 重试）；G01 复核范围见[审查记录](reviews/2026-11-15-fnd003-g01-review.md)。见[部署手册](CODEX_AGENT_DEPLOYMENT_GUIDE.md)、[A–G 开发报告](reports/2026-11-15-fnd003-development-report.md)和[运行收据](reports/2026-11-15-fnd003-agent-runtime.json)。通过 [Draft PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4) 交付，当时为 review。该 PR 后续按所有者授权合入 main。
