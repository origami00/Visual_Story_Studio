# 2026-11-18 DDP-03-ROUND DevelopmentReport A–G

## A 本轮范围

按所有者对上轮指定版本的通过落实 PR #40。DDP-03-ROUND 由 C03 主责 SSE，B02 负责数据库快照和回放，E03 负责事件写入适配，F02 与 G03 独立复核，A01 集成。当前状态为 `review`。 [PR #40](https://github.com/origami00/Visual_Story_Studio/pull/40)

## B 实现

- 受信原生宿主可配置一个短期事件适配器。写入校验精确 Host 和 Origin、独立 Bearer、CSRF、来源、会话、任务和幂等键。SQLite 事务再次验证来源及权限，提交后唤醒 SSE，重投返回原回执。
- 一致性快照在一个 SQLite 读事务中返回项目任务、开发会话、水位及绑定信息。回放从已应用游标恢复。游标和任务版本用十进制字符串，数据代次与权限作用域由服务端重新核验。
- SSE 每批读取最多 16 条可见已提交事实。通知和周期读取支持提交前后衔接，发送阶段释放库锁。热窗口为七天，过期或失效返回快照恢复指示。停机信号结束已建立的流。 [接入与复跑说明](../../../dashboard/service/README.md)

## C Git

PR #40 的送审 head 为 `e2bafafe42a0e57a3165ec9087ee7ebcdde09ac7`，合并提交为 `ce792ade2b48b951c6a0ada36abb1fa471fc0501`，树与送审版本相同。合并后的主干 Foundation 成功。 [合并提交](https://github.com/origami00/Visual_Story_Studio/commit/ce792ade2b48b951c6a0ada36abb1fa471fc0501) · [主干 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44230466964)

候选分支为 `codex/ddp03-round-engine-20261118`。C03 `679e9863d14f871d1fab30bbb462873aeff5077b`、B02 `ba0c8601cb129a72d4065b791adbca8a402a7a7c`、E03 `3a55f95545748929247f34b4906a3057c437fab7` 均在限定路径内拣选。变更集中在 `dashboard/service/` 与本报告。

## D 验证

| Windows x64 MSVC 命令 | 结果 |
|---|---|
| `cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check` | 退出 0 |
| `cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1` | Debug 42/42 |
| 同一测试命令加 `--release` | Release 42/42 |
| `cargo +1.100.0 clippy --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 --all-targets -- -D warnings` | 退出 0 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py`、`git diff --check` | 全部退出 0 |

Windows 合成 HTTP 用例验证两项目隔离、只读令牌与 CSRF 拒绝、重复投递、旧数据代次、错误作用域和游标、断线补读、提交后新帧和保持 SSE 时停机。存储用例验证 F 边界、分页与历史保留。F02 复核写入授权，G03 复核快照、回放、游标与通知，均给出当前范围的复核结论。首次 Clippy 提示未使用的内部导出，已移除并重跑。

锁文件仅登记已锁定的 `futures-util 0.3.34` 为直接依赖，另启用既有 `serde_json 1.0.154` 的 raw_value 特性。Cargo.lock（LF）SHA-256 为 `366c01f4a45bf8d1848cfb7238b020aa8ed7902303764b534bf9a1a22e7516ae`。

| 本机日志 | SHA-256 |
|---|---|
| `debug-final.log` | `2e385b7b14c0fea13dda963350b3c90976eaed56486fe73a83a214c426e914c7` |
| `release-final.log` | `a346e66ff02cdce8d08a5856d34e2633e2b048c20811d9d023cd38b01a9a1223` |
| `clippy-final.log` | `24092b8f9fcbb43a7e2aaff0be7e767f66dd725209e245096477640e68832c85` |

日志保存在 `F:/VSS-Worktrees/ddp03-round-engine-logs-20261118`。

## E 进度

主应用 P0-02 为 `in_progress`。DDP-02-ROUND 为 `accepted`，DDP-03-ROUND 为 `review`，DDP-04-ROUND 为 `proposed`。三个独立实现工作树均交付，计划、合格、派发、启动、同时活跃峰值和完成数均为 3，失败和阻塞均为 0。两种 Sol 承担存储与适配器实现，Astra 负责序列与回放。

## F 验证边界

运行时证据使用 Windows 临时目录和合成库。浏览器 IndexedDB 与标签页级持久化、实际适配器分发及安装发布阶段另行验收。实时流中强制令牌到期、受控背压期间窗口推进和精确订阅竞态注入本轮未运行，相关逻辑经 G03 源码核对。上下文于 11:36 实测 71.78%，剩余 233,766。

## G 接续

所有者复核 DDP-03-ROUND 的指定 PR/head。通过后核对 T04 前端兼容证据，由 D01 与 G04 推进 DDP-04-ROUND 的真实接口、首屏与浏览器断线恢复。 [统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)
