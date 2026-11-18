# F01 GitHub Actions 与本地化审计

日期为 2026-11-18（Asia/Shanghai）。审计基线为 `ea8df42b65c07c4f01ce6e0c643c4634436ea05e`。状态为 `review`。工作流定义来自同一基线，运行事实来自 GitHub Actions API 和精确 head 检查。主干规则为 [main-governance](https://github.com/origami00/Visual_Story_Studio/rules/27316392)，Active，必需检查是 `validate-foundation`，所需 GitHub 审批数为 0，PR、删除和非快进保护生效。

## 已有触发与重复

| 工作流 | 触发与主要成本 | 本地替代或路由 |
|---|---|---|
| Foundation Windows Validation | `foundation/**` push、指定目标分支的 PR、手动。Windows 单作业运行 Foundation、会话证据与岗位配置检查 | 每次准备推送前在 Windows 运行三项 preflight。同一修订集中推送，保留 required PR 检查 |
| P0-02 Migration Runner Windows x64 | Runner 路径 PR 和手动。Rust 安装、fmt、clippy、Windows 原生测试，双卷专项见 PR #35 | 用本机目标缓存运行例行全量与专项。PR 或主干按治理各留所需验证，已有同 head 证据时合并重复手动派发 |
| FND-009 Windows Environment Isolation | 隔离层路径 PR 和手动。单 Windows 作业内运行三环境用例 | 日常本地跑合成三环境，相关 PR 继续运行原生检查 |
| FND-005 Native Compatibility | spike 和工具链路径 PR 及手动。包含重复的 Foundation/会话证据、SQLite、Tauri 安装构建 | 本地复用 pnpm/Cargo 缓存。若后续优化远端步骤，分别核对独立手动及 PR 模式的覆盖，保留需要的结果 |

现行四个工作流均未配置并发取消或 Actions Cargo 缓存，无 GitHub job 矩阵。FND-005 明确禁用 setup-node 的包管理器缓存。DDP-00 的共同解析图需要新的独立复现证据，复用一次候选 PR 流程，范围仅含合成兼容探针。

## 运行样本

GitHub API 返回最近 50 条记录，覆盖北京时间 11 月 17 日 17:48 至 11 月 18 日 09:40。45 条成功，5 条失败，取消记录和 `run_attempt>1` 记录各为 0。40 条由 PR 触发，10 条手动触发。Foundation 41 条，Runner 9 条。PR #36 关联 30 条样本记录，应在本地核对 TOML 路由和 Python 契约后集中推送。总量和计费分钟需要账单来源。[Actions 运行列表](https://github.com/origami00/Visual_Story_Studio/actions)

PR #35 的固定 head `13c9b36e1dcda632ed0207ab7c249d33e6e7e2d6` 在打开 PR 前手动通过两个工作流，开 PR 后同一提交再触发两个工作流，四次均成功。样本中这两对是同一工作流和同一 head 的重复。最慢的五次都是 Runner，从 GitHub 的启动与更新时间测得约 9.1 至 10.4 分钟，供排期参考。[Runner 手动](https://github.com/origami00/Visual_Story_Studio/actions/runs/44091637109) · [Runner PR](https://github.com/origami00/Visual_Story_Studio/actions/runs/44093365301)

### 接管回读

本轮 API 样本扩至 70 条，覆盖北京时间 11 月 17 日 12:31 至 11 月 18 日 10:14。54 条成功，16 条失败。56 条由 PR 触发，14 条手动触发。Foundation 57 条，Runner 13 条。取消和重跑各 0 条。同工作流与同 head 的重复仍是 #35 的两对。成功运行最慢的是主干 Runner，约 10.38 分钟，按运行时间计算。账单计费未核实。 [主干 Runner](https://github.com/origami00/Visual_Story_Studio/actions/runs/44086537844)

## 可执行的本地化清单

1. 优先减少每个 PR 的推送次数。采用当前三个本地 Foundation 命令，合成运行结果随 head 记录。一次本地预检支撑一次远端 PR 派发。
2. 对同一 PR 仅在旧 head 已被替换时取消旧远端运行。若实施 workflow 级取消，以工作流与 PR 编号分组，主干和手动验证使用其他组。逐项确认 `validate-foundation` 对新 head 可观察。
3. Runner 的例行 fmt、clippy 和测试继续本地执行。远端保留受路径约束的原生验证、真实跨卷证据和需要的主干复验。避免同一 head 先手动重复运行再开 PR。
4. 后续若引入 Cargo 缓存，以锁文件、Rust 版本及目标三元组控制键值，并保留无缓存可复现的回退。先从原生耗时最多的 Runner 测量收益。
