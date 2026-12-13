# 第五批后续 · 保全副本独立只读检查

状态：review。VSS C02/D02，基线 5cb29d3，仅 Development 单账户、合成验证。

本批提供已登记保全副本的独立核验、小说章节/剧本元素/正文变体及不可变历史检查点读取，以及用户明确选择后的原生另存 TXT。原项目打不开时也能使用；不打开原数据库、迁移锁或 sidecar，不修复、登记或激活副本，不修改原项目与本机登记。

## 已批准决策与当前桌面边界

[数据库接续](https://chatgpt.com/space/page_82b82645ff5c8191bbf6902a393295b7) 明确记录 PR #27 的 P0-03-01..05 已批准，managed windows_host 的 NEW/MOVE/RESTORE 在各自合成范围已 accepted。本地设计文档保留制定时 proposed 标题，不能据此否认已记录的批准。既有实现采用可信捕获、注册代次、持久恢复/激活意图、独立确认和最后提交唯一活动指针；PM-05/PM-15 继续有效。

当前桌面使用 vss.development.binding.v1：create_new 一次登记 Project、actor、根与数据库 NTFS 身份。其 preservation bundle 和 backup catalog 不是 managed capture/activation receipt，没有可证明的激活代次协议。相同 Project ID、完整复制或通过字节核验，都不授予替换 v1 登记的权限。本批不把 managed 合成授权推广为桌面任意重绑，也不引入新权威库。

下一步激活须先明确批准桌面 v1 到现有可信代次模型的映射、旧登记保留与回退：稳定主体、登记来源、同次捕获与所有受管/外部载荷证明、唯一活动指针、旧 worker 失效、环境登记锁先于项目锁、原故障包不访问、可重入持久意图、陈旧确认拒绝、提交不确定回读及断电恢复。不得用覆盖 JSON、改文件 ID 或重新 register 代替这些条件。真实 Windows/NTFS、故障点进程退出及独立审查是启用可写恢复前的证据要求。

## 原生契约与接线点

独立适配器位于 src-tauri/src/host/backup/inspection.rs，复用现有 Desktop、BackupState，由组合入口注册以下五条命令：

- recovery_copy_sources(projectId)：读取当前账户已有 Binding 与 backup catalog，不要求打开源项目。每条来源包含绑定登记及精确清单记录的 contextHash。无可信清单摘要的旧记录保持不可用，不在故障场景提升权限。
- recovery_copy_choose(source)：原生选择含 backup.json 和 project/ 的外层副本目录。只签发 30 分钟的 Inspect 读取 token，不能传给 Backup/Restore 或项目打开命令。取消不写文件。
- recovery_copy_inspect(source, jobId)：从精确登记来源核对 manifest SHA-256、全部目录/文件、每项大小与 SHA-256、固定迁移谱系/实际 schema、归属、FK/完整性、素材库存和项目 marker。允许相同清单字节的新位置只读核验，报告始终 readOnly=true、canActivate=false。
- recovery_copy_read(source, request, jobId)：catalog、versions、units、text 四种读操作。每次从本机登记重验上下文，并重新完整核验副本，保持全部文件无写/删除共享的 native pins，再以物理 RO + query_only 连接读取。文稿/段落/历史元数据每页 64 条，正文每页约 8192 UTF-16 单位，保持代理对及 CRLF，全文超过 64 MiB 明确诊断，不截断为“完整”。
- recovery_copy_export(source, selection, expectedSha256, jobId)：不接收 renderer 正文或目标路径。原生重读所选完整文本，核对作者所见全文摘要，独立目录对话框后再次核验来源、登记、选择与摘要。拒绝应用登记、原项目、保全副本及其子目录，以既有无覆盖 UTF-8 TXT 发布流程另存。输出不是新的可写项目。

Source 只含 projectId、backupId、copyToken|null、contextHash。所有路径来自原生登记或 picker capability；窗口需通过现有 owner 检查。jobId 可用现有 backup_cancel 取消。选择 token 用现有 backup_release 释放。任何失败保留原材料，不保存验证结果到 catalog，不修改现有登记。

src/recoveryCopy/PreservationInspector.tsx 为独立 React 路由，入参 projectId、closeRequest?、onClose。主入口由组合任务接线，不能将该页返回对象装入 writer 或编辑器。模块独立注册于 main.rs 仅供 portable 服务测试；五条 Tauri invoke 注册和项目库按钮由主控整合，未接线版本的 Windows 编译存在预期 dead_code 警告。

## 投影范围

小说以真实 Document/Work 和 chapter placement ID 读取，可检查归档作品中的小说章。schema 004/005 的小说沿用相同严格正文/结构校验，以专用物理只读 helper 忽略当时不存在的 Work 归档列；绝不升级或为保全副本加列。

剧本逐原生元素读取和另存，不拼接为声称字节相同的整本文稿；变体以真实 node/variant 与拥有块核验。历史只显示已有不可变 Revision 检查点，选中时核对原始快照 SHA-256、归属与封闭操作/收据链，未创建虚拟历史。早于归档格式的剧本/变体、归档的剧本/变体、软删除对象和未知结构给出明确保留诊断；增量操作及其他快照继续留在完整副本，不声称全部历史已投影。

进入其他文稿/记录或分页后需重新确认另存。请求串行，未完成原生读取/另存期间关闭会请求取消并排队，目录能力在退出时释放。浏览器没有本地正文缓存、文件权限或恢复副本写入口。

## 验证边界

Portable SQLite 测试检查物理 RO/query_only、真实归属、关闭原连接后独立读回当前/封存正文、剧本元素、变体、归档小说、schema 004 不升级及 Unicode/混合行尾分页。Windows 专项检查故障原库与三个 sidecar 保全、旧登记不重绑、重复核验、缺失字节不修复、文件 pins、陈旧上下文与独立导出位置；本轮仅完成交叉编译，实际 Windows 执行待实机。

Linux Chromium tests/preservation-flow.mjs 使用合成 IPC 检查独立副本选择、完整分页、历史切换、重新确认原生另存、陈旧拒绝、关闭排队和 token 释放，不替代 NTFS/真实 Tauri 或断电测试。源正文和 sidecar 的真实字节检查由 Rust SQLite/Windows 专项分别承担。

本轮实际运行：统一 test-core 为 96 passed、2 ignored（新增 6 项）；前端为 409/409；产品与合成 fixture 类型检查、Vite build、preservation-flow 合成 Chromium 通过。Windows GNU 全目标交叉检查通过；实际 Windows 原生测试、NTFS 句柄与真实对话框/断电验证未执行。未改迁移或主依赖。
