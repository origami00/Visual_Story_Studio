# 2026-11-18 DDP-02-ROUND DevelopmentReport A–G

## A 本轮范围

所有者复核并明确授权 PR #39 的 head `ffe3265031268d5bc76cb3ec5ffbe351256fa221` 进入 `main`。DDP-02-ROUND 由 C02 主责 HTTP 认证，E03 实现 Windows 路径与进程边界，G03 独立复核，F02 提供安全设计复核，A01 集成。当前为 `review`。 [PR #39](https://github.com/origami00/Visual_Story_Studio/pull/39)

## B 实现成果

- Windows Known Folder 解析受信本地根。三环境使用分开的 DACL、配置、库目录和文件实例锁，固定 IPv4 回环端口为 4310、4311、4312。对托管目录及现有文件校验所有者、ACL、重解析点和链接身份。已有实例或占用端口明确报错。
- 私有身份记录带环境、实例 UUID、数据代次和初次创建状态。可信首次启动可恢复中断的初始化。已就绪数据库缺失、孤立 sidecar、库身份不符均停止开库。正常和超时排空均先关闭 SQLite 再结束持有实例锁的生命周期。
- 原生进程用私有启动器输入管道接收一次性随机字节，先向 Windows 核对当前 TCP 连接的服务端 PID，再在同一 HTTP/1 连接上完成兑换和认证状态查询。F02 提出的端口重新绑定风险经实现和 G03 复核解决。
- REST 提供最小匿名健康、一次性 bootstrap、认证状态和受信项目的只读元数据。Host 与浏览器 Origin 精确匹配，凭据基于进程内生存期和实例、环境、代次及项目。只授权查询当前状态的令牌无法访问项目端点。

## C Git 与路径

PR #39 合并提交为 `10797ab7f949e110bd5b0259699b987bb9daee9a`。实际父提交及文件树与核验预期一致，合并后主干 Foundation 通过。 [合并提交](https://github.com/origami00/Visual_Story_Studio/commit/10797ab7f949e110bd5b0259699b987bb9daee9a) · [主干 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44227221052)

DDP-02 使用 `codex/ddp02-round-runtime-20261118`。C02 `c5b80053370256da60621c71c50463ef226ceed6`，E03 `0a1cd21e0ed92b6227a6cf9e1215cf0812ffe06d` 与 `e4b1dacb6da084a459bf275abba9a70c4de60987` 按限定路径拣选。运行时、HTTP、只读观测接口、锁文件和测试在 `dashboard/service/`。PowerShell 启动器在 `scripts/dashboard/start-dashboard.ps1`。 [开发与复跑说明](../../../dashboard/service/README.md)

## D 实际验证

| Windows x64 命令 | 结果 |
|---|---|
| `cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check` | 退出 0 |
| `cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1` | Debug 27 库测试、1 二进制测试、9 集成测试，通过 37/37 |
| 同一 `test` 命令加 `--release` | Release 通过 37/37 |
| `cargo +1.100.0 clippy --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 --all-targets -- -D warnings` | 退出 0 |
| `cargo +1.100.0 build --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 --release --bin vss-dashboard` | 退出 0 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py` | 全部退出 0 |

运行时测试覆盖三环境并存、重复启动与端口冲突，错误 PID 的连接接收零字节，跨环境拒绝，精确 Host/Origin，单次兑换与过期，客户端断开后保持服务，未完请求排空超时后关闭 SQLite 和重启读回。PowerShell AST 校验和独立替身进程的管道、就绪输出与停止帧验证通过。另用实际 Release 二进制确认真实管道中的非法帧被拒绝、普通文件输入在解码前被拒绝，两项都在开库前退出且未输出输入内容。

| 本机证据 | SHA-256 |
|---|---|
| `Cargo.lock`（LF） | `3c3921a8d7a9c2940adfca809407af750f34e07228dda8af74e6bb184cf4fc5c` |
| `debug-review-1.log` | `3b49d8ff3c7c4cae5456a31578ac6d68da1e83859f17bb2e140fbe826226ef8f` |
| `release-review-1.log` | `2419358fe81469a0c2d796d1c1a822fff42e0f444607b2ec6ce8697b9313cf5d` |
| `clippy-review-1.log` | `ce617ef48e6fd9124fd34bc6ad31eb49eae4d3350263826ae1221052579eeb2e` |
| `build-review-1.log` | `4c3d1b5078d4d53a264e690e890416745b5a8a449f9a3eeff2f8d762fc88bec3` |
| 最终 `vss-dashboard.exe` | `90d91c6ef7c43671ba16b3f2d3e4fbaf86582addb4209b30466105a88075d418` |

本机日志位于任务隔离证据目录。锁图的 140 个 registry 包条目按版本、来源和 checksum 与 DDP-00 探针相同。Hyper 单连接客户端额外解析 `try-lock 0.2.5` 与 `want 0.3.2`，均为 MIT，已按锁下载和编译。两项精确版本的 OSV 查询均无命中。 [OSV](https://osv.dev/)

## E 三条主线

- A 主应用 P0-02 为 `in_progress`。
- B DDP-01-ROUND 为 `accepted`，DDP-02-ROUND 为 `review`，DDP-03-ROUND 为 `proposed`。
- C C02 的 GPT-6.1 Sol 与 E03 的 GPT-6.2 Sol 在不同写入路径交付。实现批次 planned_slots、eligible_tasks、dispatched_agents、started_agents、peak_active_agents、completed_agents 均为 2，blocked_agents 与 failed_agents 均为 0。审读另行记录。该阶段只有两个独立实现路径，项目并发设置沿主干，历史桌面受控验证容量至少 12。

## F 风险和未验证范围

首次认证启动测试发现在连接结束前遗漏了最终响应收尾。修复后在同一连接驱动到完成。异常排空曾绕过显式数据库关闭，现先取出受控 SQLite 句柄并关闭，新增运行时回归。G03 与 F02 完成复核。

测试使用合成库、回环连接和临时文件。实际 AppData 安装、跨 Windows 用户运行、强制终止与操作系统故障、浏览器配对、HTTP 业务写入和 SSE 随消费阶段验证。凭据摘要比较使用定长扫描，未进行专门的时序验证。11:10 本对话的原生上下文使用率为 62.12%，剩余 313,836。

## G 下一步

所有者复核 DDP-02-ROUND 的指定 PR/head。该门禁通过后由 C03 接续 DDP-03-ROUND，由 G03 验证已认证事件摄取、SSE 持久游标、断线补读和恢复后数据代次。 [统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)
