# DDP-00 Windows 合成兼容探针

这套探针用于 DDP-00 候选依赖审查。以 Rust 1.100.0 MSVC x64 运行该目录自己的 Cargo.lock。Axum 使用 `http1,json,tokio`，SQLx 仅使用 `runtime-tokio,sqlite`。具体 crate 版本、feature 和独立解析图以 [Cargo.toml](Cargo.toml) 和 [Cargo.lock](Cargo.lock) 为准。Windows x64 的 `cargo metadata --locked --offline --filter-platform x86_64-pc-windows-msvc` 回读了以下版本、MSRV 和许可证。

| Crate | 版本 | MSRV | 许可证 |
|---|---|---|---|
| axum | 0.8.9 | 1.80 | MIT |
| tokio | 1.54.1 | 1.85 | MIT |
| serde | 1.0.229 | 1.56 | MIT OR Apache-2.0 |
| sqlx / sqlx-sqlite | 0.9.1 | 1.94 | MIT OR Apache-2.0 |
| libsqlite3-sys | 0.40.0 | 1.88 | MIT |
| tempfile | 3.27.0 | 1.63 | MIT OR Apache-2.0 |

`cargo tree -e features -i libsqlite3-sys` 确认 `bundled` 已启用，两个构建配置实测 SQLite 3.54.1。RustSec 为 RUSTSEC-2026-0459 标注的修复范围是 `libsqlite3-sys >= 0.39.0`。本记录核验了该公告与当前锁图的关系。 [RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0459.html)

## 本机复跑

在本目录运行以下命令。已有锁定依赖缓存时可为 `tree` 和 `test` 添加 `--offline`。如需分离构建目录，在本次 PowerShell 进程中设置 `CARGO_TARGET_DIR`。磁盘夹具由 TempDir 创建和回收。

```powershell
cargo +1.100.0 fmt -- --check
cargo +1.100.0 tree --locked --target x86_64-pc-windows-msvc -i libsqlite3-sys
cargo +1.100.0 test --locked --target x86_64-pc-windows-msvc -j 1 -- --nocapture --test-threads=1
cargo +1.100.0 test --locked --release --target x86_64-pc-windows-msvc -j 1 -- --nocapture --test-threads=1
```

## 实测用例

| 用例 | 覆盖范围 |
|---|---|
| `loopback_health_queries_sqlite_after_same_port_restart` | Axum 处理器在同一进程内通过 SQLx 读取内存库，TCP 客户端回读 HTTP 200 与 JSON。验证端口冲突、请求结束后的关闭及同端口重绑 |
| `registry_ids_and_assignments_have_the_approved_scopes` | 同一实例的 A01 唯一，两项目可分配同一岗位并使用同一任务号，拒绝未分配岗位与跨项目任务的会话写入，并对账行数 |
| `connects_with_wal_json_and_foreign_keys` | 记录 SQLite 实际版本和编译选项，两个连接均验证 WAL 和外键拒绝，第一个连接执行 JSON 查询 |
| `wal_snapshot_includes_only_committed_rows` | `VACUUM INTO` 采集已提交 WAL 记录，排除当时未提交的记录。目标冲突后逐字节核对原快照，重新打开回读和检查完整性 |
| `failed_migration_rolls_back_ddl_and_version` | 旁路连接收到 `SQLITE_BUSY`。迁移事务内触发唯一约束错误并回滚 DDL 和版本行，关闭连接再打开验证 |

探针的交付范围到端口生命周期和合成库约束。后续验收覆盖应用级身份授权、进程重启、在途请求排空、原子发布、异常终止与正式迁移恢复。快照用例对应 `VACUUM INTO`，SQLite Online Backup API 由后续选定的备份机制决定验证范围。

历史 Windows 兼容性验证由[当时的工作流定义](https://github.com/origami00/Visual_Story_Studio/blob/225a54fdc5a3c1690175b1982a65d27c76cecad8/.github/workflows/ddp00-round-compatibility-windows.yml)运行。主线 B 已于 2026-11-25 转为文字交付。
