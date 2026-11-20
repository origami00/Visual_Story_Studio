# 2026-11-18 DDP-07-ROUND DevelopmentReport A–G

## A 本轮概览

本轮交付开发会话的创建、收尾、A–G 报告、来源索引和历史修订，状态为 `review`。C02 主责，A01 集成。G03 验证正常流程，G02 验证并发与回滚，G04 验证真实浏览器，G01 与 F02 分别复核架构和公开数据边界。产品实现及最终本地验证基线为 `7da7e73c99714a0edd92e8086b4b60469bd5b9b0`。 [ROUND 准入](../dashboard/DDP-00-ROUND-ADMISSION.md) · [Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43)

所有者已复核并授权合入 PR #44 的 `347b998004b33ec1cf9d514aaf49133f08650a84`。合并前回读目标 `main`、实际 head、可合并状态、规则和必需的 `validate-foundation`。合并提交为 `ac11a8cf47dac45bee7d027aefa185c34d4fd5ab`，第一父为 `8131f67fa643c30453beca60833a065080eb4c83`，第二父为获授权 head。合并提交与获授权 head 的 Git 文件树均为 `43de9bbc07fbbf207032774a2d540ba67586df4e`。主干 Foundation 成功后开始 DDP-07-ROUND。 [PR #44](https://github.com/origami00/Visual_Story_Studio/pull/44) · [合并前 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44244650974) · [主干 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44245125324/job/134602115424)

## B 开发成果

- 操作员可通过原生 `report-round` 或单独授予写权限的 HTTP 会话创建、收尾和显式修订。一次事务分配项目内轮次号、关联任务、记录请求与结果。重试同一请求返回原业务结果。版本或同键内容冲突会明确拒绝。
- 收尾先记录操作员声明，再选择项目内已提交事件的截止序号，按项目、会话和任务归集本地 Git、实际运行、GitHub、任务及 Agent 观察。A–G 段落带事实类别、来源 ID 和水位，未知覆盖有原因。报告保留首次收尾时间，每个修订另有自己的取证时间。封存会话只改会话状态。
- 同一事务先写 `report_sources`，再发布不可变报告、会话状态及 SSE 对应事件。每个会话的 `report_id` 稳定。上版哈希和证据集合会在修订前核对，迟到事实须明确追加新修订才能进入报告。
- INT-002 v0.1 以原始 UTF-8 字节计算包哈希。读取器核对外部会话 UUID、项目内公开任务号、受信操作员及实际包格式。公开部分保留外部声明归因、允许展示的 Git 观察和覆盖缺口。源码目录、原始 Git 参数与任意本地文件不成为浏览器读取能力。
- 已配对的只读浏览器可查看 A–G 七节、来源、缺口、报告哈希与提交水位，固定选择旧版后仍可接收新事件。历史引用窗口超过 100 版时，可用明确修订号读取旧版。归档、旧格式不兼容和完整性错误有独立处理。 [操作说明](../../../dashboard/service/README.md#ddp-07-round-每轮报告)

## C Git、改动与恢复

集成分支为 `codex/ddp07-round-integration-20261118`，代码基线为 PR #44 的合并提交。送审 head 与同 head CI 见 PR 和统一路线图。

| 路径 | 变更 |
|---|---|
| `dashboard/service/src/reports/` | 写事务、A–G 内容和来源、隐私检查、封存读回、INT-002 桥接 |
| `src/api/`、`src/runtime/`、`src/main.rs`、`lib.rs` | 读写路由、独立的报告写入身份、原生入口及既有服务集成 |
| `src/store/mod.rs`、`src/collectors/local/` | 复用现有严格 JSON 解析与受限相对路径规则 |
| `dashboard/service/tests/round_reports.rs`、`round_report_atomicity.rs`、`round_bridge.rs` | 同会话本地/远端证据、并发与故障恢复、真实导出包兼容性 |
| `dashboard/web/src/`、`dashboard/web/e2e/`、两份 README 及项目接续文档 | 中文报告面板、历史选择、请求取消与过期身份处理、Edge 场景与运行说明 |

数据库沿用 v1 的报告、来源、会话和追加事件表，Rust 与前端锁文件沿用主干。若需回退，先停止新报告写入，经 PR 撤回本轮代码。已有封存行、来源链接及 v1 事件保留在原库。需要恢复历史库时，用已有备份在新位置、以新代次恢复。 [恢复说明](../../../dashboard/service/README.md#版本回滚和恢复)

## D 验证与证据

| 实际命令或场景 | 结果 |
|---|---|
| `cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1`，另加 `--release` | Debug 和 Release 各 152 项通过，0 项失败。默认忽略的显式夹具见下 |
| 相同 Rust 工具链的 `fmt -- --check`、全目标 `clippy -- -D warnings` | 均退出 0 |
| `cargo test --test round_reports`、`--test round_report_atomicity`、`--test round_bridge` | 正常与隔离路径 3 项、并发/回滚 9 项、真实 PowerShell 导出与封存 2 项，均包含在全套运行中。桥接覆盖真实 SHA-1/256 Git 工作树 |
| `cargo test --lib reports::bridge::tests::actual_exporter_imports_atomically_and_reuses_exact_bytes -- --ignored --exact` | 显式执行，1 项通过，覆盖真实导入、原字节重试、冲突、撤销及写入失败回滚 |
| `cargo test --test github_collector real_rate_deadline_recovery_after_restart_observes_new_head -- --ignored --exact` | 前轮的实际限流等待回归 1 项通过，运行 120.18 秒 |
| `pnpm.cmd install --offline --frozen-lockfile --registry=https://registry.npmjs.org`、`pnpm.cmd typecheck`、`pnpm.cmd test`、`pnpm.cmd build` | 均退出 0，Vitest 37 项通过 |
| `node dashboard/web/e2e/runtime-browser.mjs`，Windows x64 原生服务、临时 SQLite 与 Edge 157.0.4341.60 | 报告 20/20、空报告 11/11、本地回执 16/16、GitHub 19/19、原有填充项目 14/14、原有空项目 10/10。六次均退出 0 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py`、`git diff --check` | 均退出 0 |

G03 实际编译并运行临时 `rustc --test` 夹具，导入通过和失败回执，核对来源及旧 SHA 适用性。G02 用两条独立 SQLite 连接并发创建和收尾，并分别在暂存来源后及发布通知前使事务失败，重开后核对零残留和原键重试。G04 通过真实环回 POST 创建和封存，配对浏览器的写入请求被拒绝。新标签页重新配对仍读回第一版原内容与哈希，第二版通过原有 SSE 连接出现，任务仍为 `ready`。实际两版的项目截止序号为 `12`、`15`，SHA-256 分别为 `53a566229698252e9df0209a670f970c2f35f1187e2404eeb256ad017f18299a`、`af88b9bd5b1076acd05dbc0fec1633a3fd6104c3e71e72f0a2bff711ea3e4abe`。最初多个原生测试同时编译时，有一次 Git 观测超时。该用例单独及串行重跑均通过。 [事务回归](../../../dashboard/service/tests/round_report_atomicity.rs) · [正常流程](../../../dashboard/service/tests/round_reports.rs) · [浏览器复现](../../../dashboard/web/e2e/README.md)

G01 发现并复核了超过最近 100 版的历史召回，F02 发现并复核了人工声明中误粘贴私密文本的处理。普通声明、桥接输入和受支持的历史文本均经公开性检查，哈希、截止水位和封存来源还会独立校验。原始素材和日志仍由原有访问边界管理。

| 本机日志 | SHA-256 |
|---|---|
| `code-debug.log` | `6c9e7f84e728f8dc5f1d7881f58193c924ad2a1dd8d760cfdd4b2e5dec6c31e6` |
| `code-release.log` | `a5341396888e2ccfabaaae9465c49eb9697ae5f25dbe41696fbdda1b93b27d91` |
| `code-bridge.log` | `b2a00fa47042d66c2a3525fe3896a0066b5f1a2ffa04ffbf9684bc70ae43ccc3` |
| `G04-final-reports.log` | `50f1ec8a7026f7bbe512c8a303d02ebe66abfe8aeca79f03c9c0ce6284f71b21` |

命令、源码版本、锁和日志摘要以及合成报告面板截图保存在 `F:/VSS-Worktrees/ddp07-round-evidence-20261118`。

## E 项目进度与调度

| 主线 | 本轮位置 |
|---|---|
| A 主应用 | 主应用继续按既有 P0-02/P0-03 路线推进。本次实现位于独立驾驶舱 |
| B 驾驶舱 | DDP-06-ROUND 已合入。DDP-07-ROUND 提交 `review`。DDP-09-ROUND 负责首版综合验收 |
| C 多智能体研发 | 领域实现、历史读取、证据归集、HTTP、前端、导入兼容性、并发和浏览器验证使用隔离工作树。集成候选形成后启动 G01 与 F02 |

`planned_slots=14`、`eligible_tasks=14`、`dispatched_agents=14`、`started_agents=14`、`peak_active_agents=12`、`completed_agents=14`、`blocked_agents=0`、`failed_agents=0`。桌面会话声明 `actual_limit=100` 个子槽位。本轮实际峰值 12 来自子会话开始/结束时间，审批、合并和正式验收仍由所有者负责。 [三线统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)

## F 风险与验证范围

封存期间持有 SQLite 写事务，报告只归集当前项目和会话内可追溯到截止时点的事实。读取近期 100 个修订引用的真实数据库测试和在更长合成列表中选择旧版的浏览器测试各自验证了对应边界。缺少项目阶段、心跳、架构决定、所有者审批或正式验收来源时会显式标记缺口。本地测试的命令结果和操作员总结均保留各自归因。公开文本检查可以识别已知凭据和私有路径形式，输入方仍需提供适合项目成员阅读的声明。超出报告、证据或桥接大小上限会返回错误。既有不兼容历史只展示可安全读取的索引。

验证使用合成研发项目、临时工作树、实际本地进程和合成 GitHub 响应。安装发布、生产创作数据、长期满载性能与首版整体恢复验收在后续阶段分别验证。

## G 接续与 GitHub Compute

合并 PR #44 后，为准确验证主干只派发一次手动 Foundation，工作流的 `push` 分支过滤仍为 `foundation/**`。其余 Rust、SQLite、前端、Edge 及等待型验证均在 Windows 本机执行。送审走已有 PR 必需检查。云端计费分钟数未核实。

所有者复核本轮 PR 和最终完整 head 后，授权合入，再核对主干及 CI。下一项为 G05/G01 与所有者的 DDP-09-ROUND，验证首版 Windows 原生服务、安全边界、恢复、最小端到端流程和性能基线。 [任务板](../../../DEVELOPMENT_TASK_BOARD.md) · [接续入口](../../../PROJECT_HANDOVER.md)
