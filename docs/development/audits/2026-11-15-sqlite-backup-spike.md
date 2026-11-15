# SQLite WAL 在线备份与恢复验证 2026-11-15

FND-005-SQLITE · B03 · validation。基线 `51872e8`，分支 `codex/fnd005-sqlite`。使用 [已审计版本矩阵](../toolchain-spike-versions.json) 中的 rusqlite 0.42.0，启用 `bundled` 和 `backup`，独立 Cargo 锁文件解析到 libsqlite3-sys 0.40.0。测试使用 Rust 和 Cargo 1.100.0，宿主与编译目标均为 `x86_64-pc-windows-msvc`。

## 复验命令

从仓库根目录执行。每次测试建立新的 UUID 临时目录，仅存放合成数据。

```powershell
. ./scripts/toolchain/Initialize-VssToolchain.ps1
$env:VSS_SQLITE_SPIKE_TEMP = Join-Path ([IO.Path]::GetTempPath()) ("vss-sqlite-spike-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $env:VSS_SQLITE_SPIKE_TEMP -ErrorAction Stop | Out-Null
cargo test --locked --target x86_64-pc-windows-msvc --manifest-path spikes/sqlite-backup/Cargo.toml -- --nocapture
```

## 断言

- 查询运行时的 SQLite 版本，断言嵌套 JSON 提取得到整数 7。
- 在 WAL 模式中关闭自动 checkpoint。先写入基础数据并通过 `TRUNCATE` checkpoint 清空 WAL，再提交一条镜头记录。源连接保持打开，且备份前 WAL 已包含帧。
- 使用 SQLite Online Backup API 从活跃源生成快照，关闭写入连接后重新打开。再通过同一 API 将快照恢复至独立的空数据库文件，关闭写入连接并重新打开恢复库。
- 源库、快照和恢复库均断言场景标题、镜头主键、外键及按主键排序的文本逐项相同，且 `integrity_check` 返回 `ok`、`foreign_key_check` 无行。源库关闭前，逐字节验证源库及 WAL 未因备份而改变。

## 执行记录

- `rustc -Vv`、`cargo -V` 均成功，版本为 1.100.0。
- `cargo generate-lockfile --manifest-path spikes/sqlite-backup/Cargo.toml` 生成 22 个包的锁文件。
- 上述 `cargo test --locked` 退出 0，默认测试配置包含 debug 信息，首次编译耗时 2 分 14 秒。测试执行耗时 0.05 秒。
- `cargo fmt --manifest-path spikes/sqlite-backup/Cargo.toml` 退出 1。本机 minimal 工具链缺少 rustfmt，测试文件已手工整理格式。

```text
SQLite version=3.54.1, JSON extraction=7
journal_mode=wal, active WAL bytes=4152
Snapshot and restored rows match; integrity_check=ok; foreign_key_check returned no rows
Source database and WAL bytes unchanged while connection remained open
test backup_and_restore_committed_wal_frames ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s
```

## 后续范围

总控后续补齐现有 stable Rust 1.100.0 的 rustfmt/clippy 组件，没有升级编译器。首次 fmt --check 检出手工排版差异，已用 rustfmt 修正。`cargo clippy --locked --manifest-path spikes/sqlite-backup/Cargo.toml --target x86_64-pc-windows-msvc --all-targets -- -D warnings` 实际 exit 0，默认 dev 配置完成于 1m27s。独立 G01 使用同一已构建测试产物和新的 UUID 临时目录复验，1/1 通过；其范围是独立运行，不冒充独立重新构建。

测试覆盖单写者已提交的 WAL 数据。并发写者、备份中断恢复、空间耗尽、生产迁移、应用接入、打包、依赖安全全量扫描均留待各自验证。SQLx 保持独立 Cargo 解析图，链接范围冲突见 [依赖审计](2026-11-15-tauri-dependency-audit.md)。候选依赖采用、独立审阅及验收待办。
