# DDP-01-ROUND SQLite 状态库

该 crate 为每轮开发面板保存项目、任务、岗位分配、开发会话、AgentSession、事件和证据。它使用独立的 SQLx 解析图。主干的 DDP-00 准入记录给出来源、消费顺序和验收边界。 [准入记录](../../docs/development/dashboard/DDP-00-ROUND-ADMISSION.md)

## 调用边界

- 启动器提供受信本地目录、应用标识、环境、实例 UUID 和数据代次 UUID。`RoundStore::create` 在首次启动时创建，`RoundStore::open` 检查已存在数据库。Windows 目录归属、ACL、重解析点和跨进程维护锁由 DDP-02 建立。
- 受信注册接口登记项目、任务、岗位、会话及执行来源。一个环境实例登记一个公开岗位号。任务公开编号在项目内唯一。开发会话与 Agent 会话的任务分配都有项目复合外键。来源撤销后，旧回执查询同样被拒绝。
- `append_event` 与任务投影使用同一写事务。V1 支持 `agent.started`、`agent.task_started` 和 `task.started`。Agent 启动任务的事实保留任务与执行会话，显式 `task.started` 才把已就绪任务推进至 `in_progress`。依赖任务须已经 `accepted` 或 `done`。
- 版本化回执对已认证来源、双键、事件作用域、`expected_version` 与解析后的 JSON 使用 SHA-256。JSON 对象按键排序，拒绝重复字段和超出互操作范围的数值。重投相同请求取得原序号与结果，新的任务变更检查当前版本。
- `save_checkpoint` 从持久事件和注册初始状态对账后才能封存。检查点保存经过核对的任务变化及项目水位。重建按水位补读后续事实，核对行和值后在一个事务内切换投影。
- 报告修订的证据关联与正文在一个事务中封存。写入方先暂存关联，再插入修订。新证据可随新修订保存。DDP-05/06/07 分别接入采集、远端观察和报告写入。

## 版本、回滚和恢复

首次初始化在目标目录的临时文件执行版本 1 迁移。DDL、身份、标识与迁移 SHA-256 同事务提交。迁移校验按 LF 计算，使 Windows Git 的 CRLF checkout 得出相同值。既有文件开库先检查主文件头、环境身份、版本与迁移记录。失败返回错误并保留已有文件。

`backup` 从已提交 WAL 视图生成一个独立备份。`restore` 校验独立备份、完整性及外键，写入调用方提供的新数据代次，然后发布到空闲路径。已有目标与源备份受保留。部署恢复时保全旧库和对应 sidecar，由启动器验证重建结果后切换活跃路径。

## Windows x64 验证

在仓库根目录执行。`--offline` 使用已安装的 Rust 工具链和本地依赖缓存。

```powershell
cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check
cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1
cargo +1.100.0 test --locked --offline --release --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1
```

测试使用临时合成数据库。覆盖归属与依赖约束、双键冲突、授权撤销、任务执行事实与项目状态分离、迁移与投影回滚、检查点重建、并发初始化及备份恢复。实际监听、浏览器认证引导、SSE 和真实项目路径随后续消费阶段验证。
