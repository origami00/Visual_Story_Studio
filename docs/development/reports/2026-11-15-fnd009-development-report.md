# FND-009 Windows 环境隔离开发报告

## A. 本轮概览

2026-11-15，任务 FND-009 由 F02 主责，G01 待审，状态为 `review`。开发会话为 `df1cde77-85ae-4831-83e9-6dfa70f65468`。本轮交付 Windows Foundation 隔离层和三环境的合成验证。

现有 Codex 环境文件登记云端工作区。FND-005 的 Tauri 夹具只有 `dev.visualstorystudio.fnd005.spike` 一个身份，并从临时运行目录派生 WebView 路径。此前的 SQLite 备份夹具独立验证了 WAL 和备份，未建立三环境绑定。本轮沿用审计过的 Rust 1.100.0 与 rusqlite 0.42.0，新增隔离层和原生测试入口。[环境隔离规范](../ENVIRONMENT_ISOLATION.md)

## B. 开发成果

- `foundation/environment-isolation/` 提供三组固定身份、受信父目录下的路径派生，以及配置、SQLite、日志和资产的环境校验。目录绑定和配置归属由 JSON 保存。合成 SQLite 的 application_id、user_version 和库内归属在访问时核对。
- 三个 Windows 探针使用独立的原生入口和合成安装路径。每个入口实际设置并回读 AppUserModelID。测试同时验证每环境的 config、data、logs、assets、cache、backups 目录不重复，以及配置、数据库、日志、资产各自可持久化读写。
- `.github/workflows/environment-isolation-windows.yml` 运行新的原生隔离验证。项目状态、两张任务板、交接文档和路线图更新到本轮进度。

## C. Git 变更

| 项目 | 已核实的值 |
|---|---|
| 工作树 | `F:/VSS-Worktrees/fnd009-isolation` |
| 开发分支 | `codex/fnd009-isolation` |
| 基线 | PR #6 的 `088d35bd9bf00cda8b328478be8ab47ddbf33364` |
| 已实测的实现提交 | `d88b15c4d39ad873fd7983580d5fc6fcf63d4d92` |
| 草稿交付 | [PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7) |

## D. 质量验证

| 位置 | 命令或验收项 | 实际结果 |
|---|---|---|
| 本机 Windows x64 | `rustc --version --verbose`，`cargo generate-lockfile --offline --manifest-path foundation/environment-isolation/Cargo.toml` | Rust 1.100.0 (`0ef1bc386`)，host `x86_64-pc-windows-msvc`，生成锁文件退出 0 |
| 本机 Windows x64 | `cargo fmt --manifest-path foundation/environment-isolation/Cargo.toml`，调整后直接运行同版 `rustfmt --edition 2024` | 退出 0 |
| 本机 Windows x64 | `cargo test --locked --offline --manifest-path foundation/environment-isolation/Cargo.toml --target x86_64-pc-windows-msvc -- --nocapture` | 退出 0。**6 项集成测试通过**，耗时 127.95 秒。构建输出记录 6 分 57 秒 |
| 同一次测试 | 三个 Win32 进程身份和 SQLite 应用 ID，18 个独立状态目录 | Development、Staging、Production 的进程身份和 DB ID 均匹配预期。三库 `PRAGMA integrity_check` 均为 `ok` |
| 同一次测试 | 24 次所属环境写入、12 次重启后读回，48 次跨环境读写请求 | 48 次请求全部返回 `CROSS_ENVIRONMENT` 和退出码 2。拒绝后读回的数据仍匹配各自写入值 |
| 同一次测试 | 复制来的配置和 DB、无归属目录、未知库版本、Windows junction、硬链接和 SQLite sidecar、非法资产键 | 对应读写被拒，复制数据库与外环境数据的合成字节保持预期 |
| 本机 Windows x64 | `git diff --check`，`Export-DevelopmentSession.ps1` | 退出 0，9 个 Git 命令记录干净的实现工作树。Windows Temp 检查剩余 `vss-fnd009-*` 目录为 0 |
| GitHub | 题为 FND-009 Windows Environment Isolation 的工作流 | 该实现提交上的格式检查、Clippy `-D warnings` 和三环境矩阵均成功。[原生 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43698451575) |
| GitHub | Foundation Windows Validation | 同一实现提交成功，包含 Foundation 基础验证、会话证据测试和岗位配置检查。[Foundation CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43698451410) |

测试输出摘要、提交和 CI 身份见[JSON 报告](2026-11-15-fnd009-development-report.json)。版本探测时，rustup 因查询 `+1.100.0` 而安装了同版本的命名工具链。本地矩阵使用已配置的 stable 工具链，其编译器也报告 Rust 1.100.0。

## E. 项目进度

FND-009 从 `ready` 进入 `review`，等待 G01 对实现与证据做独立审查。FND-010 和 FND-011 继续按项目治理和验收条件推进。

## F. 实施范围

当前验证覆盖经隔离服务发起的资源请求和静态路径归属检查。AppUserModelID 用于 Windows 进程身份。直接从操作系统访问文件的权限由 Windows 用户和 ACL 决定。缓存和备份验证了各自目录，产品对应的读写与恢复流程按专项任务接入。正式 Tauri 安装包、真实数据迁移和并行研发试运行属于后续验收，本轮合成测试没有运行这些操作。

## G. 接续

由 G01 审查 PR #7。P0-03 在实际产品接入阶段核验安装包身份、Local AppData 路由和 Tauri/CLI 权限。FND-007 的治理门禁由所有者处理。
