# 2026-11-18 DDP-05-ROUND DevelopmentReport A–G

## A 本轮概览

驾驶舱本地采集进入 `review`。E03 主责，A01 集成，G03 独立验证，F02 静态复核，G04 验证浏览器链路。输入基线为 `cb69367f467ca582e60b98c540a2323d503a2681`，最终实现和原生测试版本为 `4ae34880b2ac2286b2a7ad3b5802324b459150d4`。 [ROUND 范围](../dashboard/DDP-00-ROUND-ADMISSION.md) · [Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43)

所有者复核并授权合入 PR #42 的 `817a3fab157aa2d01fd61c10a14a9b7f9b64bf38`。合并前核对目标 `main`、无冲突、仓库允许的 merge 方法及该 head 上的 `validate-foundation`。合并提交的第一父为 `ebd054aa106061966b65740096b0b0886437b584`，第二父为获授权 head。GitHub 返回的主干树 `9c34496a0b5bbd69104e4b0d2847db16f1c3074f` 与该 head 完全一致。在 `main` 单次手动触发 Foundation 后回读同合并提交的成功作业，再启动本轮实现。 [PR #42](https://github.com/origami00/Visual_Story_Studio/pull/42) · [合并前 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44235678919) · [合并后 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44236360191/job/134573346982)

## B 开发成果

- `vss-dashboard.exe collect-local` 支持 `register`、`scan` 和 `import`。已登记操作员用本机管道指定项目和任务范围。工作树、公共 Git 目录、Git 程序及收件目录经过路径和文件身份校验。导入操作可以在原工作树退出使用后读取同一已登记收件目录。
- Git 快照记录 HEAD、分支或 detached 状态、采集时间窗及允许路径的两字符状态。中文路径、同一路径的暂存删除加未跟踪状态、Windows CRLF 和连续采集都经过实测。失败返回诊断，重复采集 ID 可回查原事实。
- 测试与构建按版本化回执导入。已核对哈希的日志、工具申报的命令结果及 Git 直接观察使用不同信任标记。带历史 SHA 的回执保留当时的版本。Git 观察、文件变化、运行、证据和对应事件按操作原子提交，已知结果和覆盖数未知的证据都能推动面板水位。运行说明含命令、输入格式、限额和失败边界。 [采集入口](../../../dashboard/service/README.md#ddp-05-round-本地采集)

## C Git 与改动

集成分支为 `codex/ddp05-round-integration-20261118`。`dashboard/service/src/collectors/local/` 实现 Windows 路径检查、Git 读取、回执校验与 SQLite 事务写入。原生入口及路径复用涉及 `src/main.rs`、`lib.rs`、`runtime/`、`store/mod.rs`。`src/api/replay.rs`、`dashboard/web/src/protocol*` 适配既有 SSE 事件。独立回归在 `dashboard/service/tests/local_collector.rs`，真实服务与浏览器夹具在 `runtime/tests.rs` 和 `dashboard/web/e2e/`。任务板、项目状态和接续入口同步记录本轮位置。

使用当前 schema v1 和既有依赖锁。若需回滚，先停止本地采集，按仓库 PR 流程撤回本轮原生与前端改动。已有观测保留在 v1 表内；旧前端遇到本轮通知会请求重取快照。需要恢复早期库状态时，使用已有的离线备份与新代次恢复流程，保全原始证据。 [状态库与恢复](../../../dashboard/service/README.md#版本回滚和恢复)

## D 质量验证

Windows x64、Rust 1.100.0、Git for Windows 2.48.1、Edge 157.0.4341.60。Rust 的 `Cargo.lock` SHA-256 为 `43cb80cdda6752477ff3ce03db798c7182319171f6f0fe6ae0f2b6bdc638b96b`。

| 实际命令 | 结果 |
|---|---|
| `cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1`，以及同命令加 `--release` | Debug、Release 各 66 项通过，0 项失败。默认忽略的交互式夹具另行调用 |
| `cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check`，同工具链 `clippy --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 --all-targets -- -D warnings` | 均退出 0 |
| `pnpm.cmd install --offline --frozen-lockfile --registry=https://registry.npmjs.org`、`pnpm.cmd typecheck`、`pnpm.cmd test`、`pnpm.cmd build` | 均退出 0，Vitest 20/20。前端构建版本 `589b2e1` 与最终实现的 Web 源文件一致 |
| `node dashboard/web/e2e/runtime-browser.mjs`，Windows 真实服务和 Edge，依次运行本地采集、既有已填充、空项目场景 | 分别 16、14、10 项通过，各退出 0。覆盖数字已知与未知的回执都经另一个 SQLite 连接导入，当前页面原有 SSE 连接收到了两次更新 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py`、`git diff --check` | 均退出 0；30 个岗位定义通过校验 |
| 将空 JSON 对象通过标准输入传给实际 `vss-dashboard.exe collect-local development` | 预期退出 1，诊断为请求无效，拒绝发生在打开目标环境之前 |

G03 使用两个真实的合成 linked worktree 和临时 SQLite，实际编译了 `rustc --test` 夹具并运行成功与故意失败的用例。重复 ID、冲突、错误来源、撤销、替换目录和指向工作树外普通临时文件的硬链接均覆盖。编译阶段修正了 SQLx 动态查询及摘要格式问题，集成测试定位并修正证据信任字段绑定遗漏。F02 发现的 CRLF 和同一路径双重状态问题均有回归。G03、F02 对最终实现 SHA 分别执行原生验证和静态复核。G04 用独立数据库连接验证真实 Edge 刷新、字段脱敏和正常退出。 [原生集成断言](../../../dashboard/service/tests/local_collector.rs) · [浏览器复现](../../../dashboard/web/e2e/README.md)

| 本机日志 | SHA-256 |
|---|---|
| `code-debug.log` | `cf0b239639c07e5cf00a5c83c9f1ff9ab688f818c3135e126dfd826eec6267cc` |
| `code-release.log` | `e45696a9a4a4650b893ff9ce4a8e14b5d85277161866c7a48737e96ce7b50096` |
| `validated-live-enabled.log` | `1535f6371413a22c1f23d45ebbc2deb9ddb183c1633d35ab6e3bc42c85eec87c` |

本机证据目录为 `F:/VSS-Worktrees/ddp05-round-evidence-20261118`。命令回执内含完整参数、源码版本、UTC 起止、退出码及日志摘要。浏览器回执还记录测试程序和编译资产摘要。

## E 项目进度与调度

| 主线 | 本轮位置 |
|---|---|
| A 主应用 | 按原主干与统一路线图延续 P0-02/P0-03 的既有工作。本轮改动集中在独立驾驶舱 |
| B 开发驾驶舱 | DDP-04-ROUND 已合入。DDP-05-ROUND 为 `review`，DDP-06-ROUND 依赖本轮合入。完整父阶段与 DDP-09-ROUND 验收各自跟踪 |
| C 多智能体 | E03、E02、B02、D01、G03、F02、G04 各有独立工作树。Git、回执、存储、测试和通知适配先行，F02 和 G04 在候选可读或可运行后验证 |

`planned_slots=7`、`eligible_tasks=7`、`dispatched_agents=7`、`started_agents=7`、`peak_active_agents=5`、`completed_agents=7`、`blocked_agents=0`、`failed_agents=0`。峰值从本轮七个子会话的开始和结束时间计算，含修正后的复验；两项后续验证依赖集成候选。`actual_limit=100` 表示桌面会话声明可用的子槽位，本轮没有跑满。用户配置为 100，主干项目配置为 6，PR #37 的 12 个并发探针和项目默认值提案另有记录。写入范围依靠独立工作树、任务路径和 diff 回读约束。 [并发证据](https://github.com/origami00/Visual_Story_Studio/pull/37) · [三线统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)

## F 风险与验证范围

Git 扫描假设受信工程目录在采集窗口内保持稳定，不能恢复两次补扫之间的瞬时文件变化。配置 include、自定义重定向及目标文件上启用的外部过滤器会产生诊断。操作员需保护已登记收件目录并提供脱敏参数；日志哈希确认读取的字节，命令执行、时间和源码版本由生成回执的工具申报。

验证使用合成研发数据。有效导入走原生采集路径并用真实服务读取，Edge 夹具的两个数据库连接在同一测试进程内。单独安装后的完整 CLI 使用、原生 watcher/T03、其他浏览器、生产用户项目和持续性能基线均留待后续范围。前轮记录的 `picomatch` 开发依赖公告仍在发布前跟踪，本轮沿用原锁。 [DDP-04 风险记录](2026-11-18-ddp04-round-development-report.md#f-风险与验证范围)

## G 接续与 GitHub Compute

本地运行 Rust、前端、Edge、Foundation 与合成回归。GitHub 除托管和审查外承担 PR 必需检查及获授权合并后的主干验证。Foundation 的 push 分支过滤覆盖 `foundation/**`，因此本轮为 PR #42 的合并提交只派发一次 `workflow_dispatch`，并以运行 head 核验归属。DDP-05-ROUND 的最终 head、PR 与同 head CI 回读保存在正式路线图。

下一步由仓库所有者复核该 PR 及完整 head。获得该版本的合并授权后核验主干和 CI，F01/G01 接续 DDP-06-ROUND 的只读 GitHub 数据关联、分页与限流补偿。 [任务板](../../../DEVELOPMENT_TASK_BOARD.md) · [接续入口](../../../PROJECT_HANDOVER.md)
