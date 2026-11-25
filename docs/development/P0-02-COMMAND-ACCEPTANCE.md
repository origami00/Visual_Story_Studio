# P0-02-COMMAND 首批事务实施与验收

任务为 P0-02-COMMAND，C03 主责，G03 独立复核。本文提出合成项目的实施与验收范围，状态为 `proposed`。采用基线 `787240c4ceb3fd485923988183c4baa8cad60218` 的冻结逻辑和固定迁移。 [统一路线图](UNIFIED_DEVELOPMENT_ARCHITECTURE_V1.md) · [ADR-009](https://chatgpt.com/space/page_81d238e552fc8191a0ac0739dca244c0) · [D10 V0.3](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)

2026-11-25 接续。已合入的合成 Windows 预览支持 `project.summary` 与用户 `document.rename`。进入主应用正常调用路径前，需把当前操作者、项目绑定和编辑会话授权接到受信原生宿主。当前提案与可运行的信封样例见 [P0-05 首条原生业务调用契约](P0-05-NATIVE-COMMAND-CONTRACT.md)。下列准入事实与矩阵保留制定时的范围。

## 准入事实

- PR #24 将真实 Windows MigrationRunner 合入主干，范围为可信绑定的合成项目 001–003，已有 MR-01 至 MR-14 的独立证据。PR #26 合入固定 004 和三环境预检，PR #29 合入固定 001 的离线合成接纳。 [PR #24](https://github.com/origami00/Visual_Story_Studio/pull/24) · [PR #26](https://github.com/origami00/Visual_Story_Studio/pull/26) · [PR #29](https://github.com/origami00/Visual_Story_Studio/pull/29)
- 005 的合成资产恢复限 Development 和 Staging 的 `d09-preview`。Production 仍为 schema 4。现行项目包移动与捕获资格尚排除含未获接纳的 D10 收据或其他负载的包。 [PR #33](https://github.com/origami00/Visual_Story_Studio/pull/33) · [项目包资格](../../crates/migration-runner/README.md)
- 在固定主干的 SQL 源码上运行 `python -B -m unittest discover -s crates/migration-runner/database/tests -p 'test_*.py'`，SQLite 3.50.2，67 项通过。该结果覆盖已存在的 SQLite 约束，Rust 命令服务仍待实现。

## 实施范围

在现有 Windows 可信项目宿主中为合成 Development/Staging 项目实现受控命令事务。继续通过注册代次、受信项目锁和同一连接进入私有批事务。调用方仅提交版本化的业务命令信封和受控类型，不获得连接、任意 SQL 或环境目录。允许路径为迁移 crate 的 Windows 宿主、专项测试和 README。新增规范化依赖前核验 RFC 8785、MSRV、许可证和 Windows 锁定构建。现行迁移 SQL、生产入口、Tauri 和 CLI 按各自任务推进。 [现有批事务](../../crates/migration-runner/src/windows_host/project.rs) · [固定收据 DDL](../../crates/migration-runner/database/migrations/003_command_receipts.sql) · [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785.html)

按 D10 V0.3，校验当前环境、项目锁、调用权限和输入 schema 后计算 JCS SHA-256，再查复合键 `(environment_id, project_id, command_id)`。相同哈希回放封存结果，异哈希返回 `IDEMPOTENCY_KEY_REUSED`。Session、目标归属和 `expected_revision` 的业务检查用于首次命令。写命令先插收据，再完成领域变更及主操作和同组操作。只读命令仅插收据，操作和操作组为空。提交成功后返回成功响应，提交状态不明时重开同一注册项目查询收据。

## G03 验收矩阵

| 范围 | 可复验结果 |
|---|---|
| 规范化输入 | 使用 RFC 8785 向量和含补充 Unicode 字符的字段名。键排序、数值与序列化满足规范，拒绝重复字段及无效输入。传输时间与重试次数变化保持哈希，业务负载变化改变哈希 |
| 当前权限与并发 | 执行成功后在同一注册代次重开。并发请求同键同哈希仅一次实际写入、回放原结果。异哈希、错误环境或项目、撤销权限、旧注册代次均被拒绝，不返回封存结果且不产生写入 |
| 首次业务约束 | Session、目标归属和修订有效时提交。失效 Session、外项目对象或修订冲突不落收据、不更新对象 |
| 收据和业务操作 | 查询型命令只增一条收据。变更型命令的主操作持有命令键，同组其他操作共享分组。漏写主操作导致提交失败，收据和领域改动整体回滚 |
| 故障及回读 | 在收据、业务变更、操作记录后的测试故障点核对 rollback。提交状态不明时使用当前授权和绑定重新查收据，证明重试不会重复修改 |

Windows 预检为 `cargo +1.100.0 fmt --manifest-path crates/migration-runner/Cargo.toml -- --check`。实现后的专项和全套使用固定锁文件，并通过 Windows x64 的 [Migration Runner Actions](../../.github/workflows/migration-runner-windows.yml) 复验。G03 核对候选 head、实际退出码、数据状态和错误回执。正式业务入口还需演练包含收据的合成包备份恢复与完整性核对。
