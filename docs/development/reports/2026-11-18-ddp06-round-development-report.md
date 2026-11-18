# 2026-11-18 DDP-06-ROUND DevelopmentReport A–G

## A 本轮概览

开发驾驶舱的 GitHub 只读接入为 `review`。F01 主责 DevOps 接入与验收边界，A01 负责实现集成，G01 独立复核。G03 验证真实 SQLite 上的合成远端请求，G04 验证 Windows 服务和 Edge。 [准入范围](../dashboard/DDP-00-ROUND-ADMISSION.md) · [Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43)

所有者对 PR #43 的 `03e7368a9df5de2ee3bf5908dc2bb0b6fb825d62` 完成复核并授权。合并前回读 `main-governance`、目标分支、完整 head 和对应的 `validate-foundation`。合并结果为 `8131f67fa643c30453beca60833a065080eb4c83`，两个父提交分别为 `cb69367f467ca582e60b98c540a2323d503a2681` 和获授权 head。主干树与该 head 的树均为 `1338849d926324faf822227b634562b2451a2cba`。主干 Foundation 成功后启动 DDP-06-ROUND。 [PR #43](https://github.com/origami00/Visual_Story_Studio/pull/43) · [合并前 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44239330487) · [合并后 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44240950107/job/134588452101)

## B 开发成果

1. 原生 `collect-github` 支持 `register`、`sync`、`watch`。操作员将项目、任务和开发会话绑定到仓库数值 ID、仓库名称、预期 base 和 PR 编号。Windows WinHTTP 仅向 `api.github.com` 发出按规则构造的 HTTPS GET。凭据由受信调用方通过私有输入交付。
2. 同一轮读取 PR、目标分支的生效规则集、精确 head 的检查页，并重新核对 PR。每页 100 条，最多四页。VSS 的 `validate-foundation` 绑定 Actions App `15368`。缺页、重复检查无法消歧、错误 App、旧 head 和不支持的规则均有可判定结果。
3. 版本化 `project.updated` 事件保存注册、领取及观察结果。SQLite 写事务核对授权、120 秒租约和领取版本。过期写入保留审计记录。陈旧的远端时间戳不能覆盖较新的 head，同秒出现不同 head 时保留两次事实并等待重新确认。失败保留上次成功时间和对应 SHA。限流与本地退避在进程重启后继续生效。
4. 项目完整快照和 `GET /api/v1/git/pull-requests` 按项目在同一读事务内取水位和公开数据。任务详情显示当前轮次的 PR、完整 head、检查及同步时间。`fresh_until` 控制绿色结论的有效期。`next_sync_at` 控制网络读取。即使 SSE 保持连接，旧的绿色结论也会按时过期。 [操作说明与凭据范围](../../../dashboard/service/README.md#ddp-06-round-github-只读同步)

## C Git、变更与恢复

分支 `codex/ddp06-round-integration-20261118` 基于本轮主干。独立复核的产品源码为 `882eb77dff334b85fb584cc8d0b21b879f695a5e`。最终本地 Rust 验证版本 `44031be689c662295a1875e3655efc214a1ae08e` 对该版本的唯一区别是测试夹具的类型别名。送审 head 和同 head CI 见 PR 与统一路线图。

| 路径 | 改动 |
|---|---|
| `dashboard/service/src/collectors/github/`、`collectors/mod.rs`、`src/main.rs`、`src/runtime/mod.rs` | 原生传输、远端协议、事务记录、受信入口与定时续查 |
| `dashboard/service/src/store/replay.rs`、`src/api/` | 项目隔离读取、读事务、水位与返回前再次认证 |
| `dashboard/service/tests/github_collector.rs`、`src/runtime/tests.rs`、`dashboard/web/e2e/` | 原生合成 API、实际重启补偿和真实浏览器回归 |
| `dashboard/web/src/`、服务 README、任务板、状态和接续入口 | 当前任务 PR 展示、协议校验、过期刷新及复现说明 |

采用既有的 v1 追加事件，数据库 schema 和历史迁移字节沿用主干。Cargo 锁中的 `httpdate 1.0.3` 从既有传递依赖转为直接引用。`windows-sys 0.61.2` 启用 WinHTTP 特性。逐包核对了 143 个锁定条目的名称、版本与校验信息。Cargo.lock 的 Git 规范 LF 字节 SHA-256 为 `383576abb8caa6284c341afa1b9bd314ea9f5b2a2e517901565892e10d4754a4`。若需回退，停止本地 `watch`，经 PR 撤回本轮代码，保留已提交的 v1 事件和原库。旧客户端已支持 `project.updated` 通知。 [v1 备份与恢复](../../../dashboard/service/README.md#版本回滚和恢复)

## D 验证与证据

| 实际命令或场景 | 结果 |
|---|---|
| `cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1`，另加 `--release` | Debug、Release 各 104 项通过，0 项失败。默认忽略的浏览器夹具和实际等待用例分别运行 |
| 同一 Cargo 工具链执行 `fmt -- --check`、`clippy --all-targets -- -D warnings` | 均退出 0，Clippy 使用锁文件与离线缓存 |
| `cargo test --locked --test github_collector real_rate_deadline_recovery_after_restart_observes_new_head -- --ignored --exact`，使用上述 manifest、目标与工具链 | 1 项通过。首次 429 后重新打开数据库，立即重试产生 0 次 GET，持久化的 120 秒退避到期后成功读回新 head，用例总耗时 120.18 秒 |
| `pnpm.cmd install --offline --frozen-lockfile --registry=https://registry.npmjs.org`、`pnpm.cmd typecheck`、`pnpm.cmd test`、`pnpm.cmd build` | 均退出 0，Vitest 30/30 |
| `node dashboard/web/e2e/runtime-browser.mjs`，Windows x64、真实服务与 Edge 157.0.4341.60 | GitHub 19/19、原本地回执 16/16、已填充项目 14/14、空项目 10/10。分别退出 0 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py`、`git diff --check` | 均退出 0 |
| WinHTTP 单次匿名 GET 私有仓库 PR #43 | 509 ms 收到 HTTP 403。仅记录状态和耗时。未验证专用私有凭据，也未推断拒绝原因 |

独立 QA 覆盖两页/四页读全、第五页上限、缺失与重复检查、旧 head、错误来源、PR 在读取期间改变、跨项目与撤销拒绝、离线和 403/429。G01 的复核发现限流曾延长绿色状态，以及长分支名在存储层被过早拒绝，两处均已修正并回归。首次集成测试修复了两个合成项目复用同一仓库标识的问题。一次并发编译撞到正在运行的 Windows 测试程序，最终 Debug、Release 和计时用例改为串行执行。 [原生集成测试](../../../dashboard/service/tests/github_collector.rs) · [浏览器复现](../../../dashboard/web/e2e/README.md)

| 本机日志 | SHA-256 |
|---|---|
| `serial-debug.log` | `9d4720c1c4c5c8d0ea94d479a06ce1e1994d03b5723ae5c780765be1fea28db1` |
| `serial-release.log` | `d0d96490f55424c93ac31a4c7917f0831ab61444af61647616753d1474519dad` |
| `serial-real-recovery.log` | `8e5ba8f443cef1a442babf89bb4febb5f5d0a230139af30d1f3244e6df1fe2b3` |
| `G04-final-github.log` | `f473dfbe145d9a038b879eb38e75fa31552618d5c65a19bdec9292ed656907d0` |

命令回执、合成界面截图和原始日志位于 `F:/VSS-Worktrees/ddp06-round-evidence-20261118`。网页构建以及 Edge 夹具针对 G01 复核的产品版本，测试别名和接续文档均未改变产品源码。

## E 项目进度与调度

| 主线 | 本轮位置 |
|---|---|
| A 主应用 | 按统一路线图继续 P0-02/P0-03。当前代码集中在独立驾驶舱 |
| B 驾驶舱 | DDP-05-ROUND 已合入。DDP-06-ROUND 为 `review`。DDP-07-ROUND 的会话收尾和报告可消费本轮输出，首版验收仍由 DDP-09-ROUND 跟踪 |
| C 多智能体研发 | F01 用本地只读 `gpt-6-luna` CLI 核验治理与验收。其余八个切片分别承担远端协议、WinHTTP、SQLite、读取 API、任务界面、原生 QA、浏览器 QA、整体复核 |

`planned_slots=9`、`eligible_tasks=9`、`dispatched_agents=9`、`started_agents=9`、`peak_active_agents=7`、`completed_agents=9`、`blocked_agents=0`、`failed_agents=0`。峰值来自实际工作区间。独立整体复核与端到端验收依赖已集成代码。`actual_limit=100` 为宿主声明的子槽位容量，F01 使用独立本地 CLI。资源与目录范围由任务分工、工作树及 diff 回读约束。 [三线统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)

## F 风险与覆盖范围

本轮对生效规则集内可唯一识别的 check runs 作判断。传统分支保护、旧式 commit status、合并队列及 GitHub 的完整合并资格需查相应数据源。超过 400 条或分页不一致会标记采集不完整。原生传输使用直连 HTTPS。专用凭据的私库成功读取、需要代理的网络、实际网络传输中的超时取消及长时间运行压力仍待部署验证。项目最多注册 256 个关联，项目查询会对该项目的历史事件排序，长期性能尚未测量。

## G 下一步与 GitHub Compute

主干 `push` 的 Foundation 触发器只匹配 `foundation/**`。PR #43 合并后在 `main` 派发了一次 `workflow_dispatch` 并核对运行 SHA。本轮的 Rust、SQLite、UI、Edge 与实际时间等待都在 Windows 本机执行，代码送审沿用现有必需检查。计费分钟数未核实。

下一项为 C02/G03 的 DDP-07-ROUND。所有者复核本轮 PR 与完整 head 并授权合并后，核对主干和 CI，再接续会话至 A–G 历史回看、重复收尾、迟到证据修订及来源缺口显示。 [任务板](../../../DEVELOPMENT_TASK_BOARD.md) · [接续入口](../../../PROJECT_HANDOVER.md)
