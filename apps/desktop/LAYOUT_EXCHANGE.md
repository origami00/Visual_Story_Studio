# P1-08 / UI-AT-12 Device 模板安全交换

状态：review；VSS C02/D02。起点 `c82fd76a015227d82cb6e6f36973b5498f86c50f`，独立分支 `codex/vss-layout-exchange-cloud-20261213`。

依据：[VSS-UI-INTEGRATION-001 V0.2](https://chatgpt.com/space/page_c44d65c8307881919e38c62c90541459) §2、§9、UI-AT-12。本批仅提供现有 Device 主窗口几何模板的可移植副本，不是完整 Workspace/项目会话导出，不改变 D10、项目登记、正文历史或数据库。未修改 `layoutTemplates.ts`、`Desk.tsx`、`Project.rs`、迁移及依赖；项目/多布局 027 由主控独立实施。

## 文件与权限契约

UTF-8 JSON 格式 `vss.workspace-layout.v1`，只允许 `schema`、公开 `name`、`layout`。布局沿用 `validLayout` 的二叉分栏树：角色仅 tree/script/properties/preview/history，轴 x/y，比例有限且严格在 0 与 1 之间；全树最多 47 节点、24 个叶区域、深度 24，必须且只能有一个 id=script 的主编辑器。导出按前序重排全部其他 ID 为 split-N / pane-N；原始视图 ID、项目/章节/工作 ID、辅助任务窗口、设备投影、路径、正文、凭据和执行配置均不在文件结构中。

分享名称由用户明确填写，默认“共享布局”，不会自动复制原本机模板名，也不从正文或路径生成。名称最多 40 个 UTF-16 单元，禁止路径分隔、控制字符、双向控制及标记字符；它只是显示标签，永不充当磁盘文件名。文件名由原生生成 `workspace-layout-<随机 token>.json`。

输入在读入和解析前限制 32 KiB。流式预检先拒绝所有未知/重复字段（含 Unicode 转义后的重复名）、数组、超量对象；之后由严格类型解码核验上下文形状、角色、比例、唯一 ID 和单主编辑器。导入要求 ID 已符合中性编号，拒绝直接导入本机偏好或项目会话 JSON。未来 schema、恶意结构、超量或损坏输入不降级、不执行、不修复原文件。正文角色 `script` 仅表示编辑器区域，不是脚本执行能力。

五个端口：`preview_layout_exchange`、`publish_layout_exchange`、`inspect_layout_exchange`、`confirm_layout_exchange`、`release_layout_exchange`。全部受既有主窗口 owner 与辅助窗口命令白名单保护；网页不能传入源路径、输出路径、项目 ID 或数据库指令。main.rs/host.rs 只有模块、状态与五端口注册，供主控手工整合。

原生选择普通本机文件并用既有 FolderGuard、只读句柄、重解析/设备/离线标记检查及有界读取获取固定副本。导入预览绑定原文件字节 SHA-256 和随机 token，有效期 10 分钟；确认始终采用当时已展示的内存副本，不重新读取后来改变的源文件。新选择、失败或取消会废弃旧导入授权；未知旧 token、摘要不符、超时或未确认均拒绝。每种授权最多一份，关闭面板释放。

导出先预览脱敏后的完整角色树与比例、公开名称、字节数及摘要，确认后才由主窗口打开原生目录选择器。复用既有 export::disk 独占暂存、同步与不覆盖发布；拒绝应用配置目录及项目目录。已完成 token 重试返回同一收据，不重复发布，不覆盖既有文件。

## 本机保存与编辑保护

确认导入只生成 `{name, layout}` 新模板，经现有 Device `LayoutStore.write` 串行/CAS 追加。复用其 NFKC 名称冲突、预设名称、32 模板上限和存储错误保护，不创建第二个原生配置库。导入不自动应用，不改变 active/previous，不复制正文，不调用辅助窗口恢复。用户随后明确应用时仍走原有布局预览和编辑器保护。

仅在 `LayoutTemplateDialog.tsx` 内新增懒加载入口、关闭保护和新模板选择；主控的 ProjectLayouts/项目注册入口不在本批范围。嵌套对话框保留键盘和输入法组合保护；等待中的操作不能关闭面板。配置并发改变时拒绝旧快照保存，保留其他窗口写入与现有草稿。

## 验证记录

仅合成数据，未运行重复全量测试。

- `pnpm --dir apps/desktop install --offline --frozen-lockfile`：通过。
- `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml layout_exchange:: -- --nocapture`：5 通过；1 个 Chromium stdio 用例默认忽略，由下述真实浏览器脚本单独驱动。覆盖中性 ID、确定性导出、字节回环、重复/转义重复/未知字段、角色/比例/单主区、47 节点边界、32 KiB、深层/数组、路径与控制字符、确认/摘要/过期、重试与失效授权。
- `pnpm exec vitest run src/layoutExchange/api.test.ts src/layout.test.ts src/layoutTemplates.test.ts src/workspaceWindows/layout.test.ts`：4 文件、22 项通过。
- `pnpm typecheck`、`pnpm build`：通过；交换界面独立懒加载。当前基线主 chunk 约 509 kB，构建提示大于 500 kB，未为此改动主应用拆包策略。
- `CHROMIUM_PATH=/usr/bin/chromium node tests/layout-exchange.mjs`：通过；真实 Device Dialog / LayoutStore / Rust codec+授权与实际磁盘 artifact，14 次原生命令请求、190 B 合成 JSON。证明私有原名、原始 ID、任务定位和未提交正文未进入文件；确认前无配置写入；取消、写失败重试、同 token 重试、名称冲突、坏文件清旧预览、追加后安全应用、编辑器实例/正文保持及并发配置冲突保护通过。
- `PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH=/usr/bin/chromium node tests/layout-templates.mjs`：通过；原有 UI-AT-07/09、拖拽、区域选择、投影收纳、项目任务布局与损坏回退回归。

最后的授权失效断言修正后，针对性原生复验仍为 5 通过 / 0 失败 / 1 忽略。`cargo fmt -- --check`、`git diff --check` 通过。独占缓存执行 `cargo clippy --locked --target x86_64-pc-windows-gnu --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets --no-deps -- -D warnings` 通过，无新增 lint 豁免。

Chromium 适配器使用固定临时文件替代 OS 选择器，实际调用生产 codec/授权服务，以独占新建、同步、读回验证生成合成文件；不打开项目或创建数据库。Windows 主窗口 HWND 准入、原生文件/目录选择器、FolderGuard 文件竞争、NTFS 发布、MSVC/WebView 和真实中文输入法仍待 Windows 运行验收，不能以 Linux 浏览器结果替代。浏览器脚本使用 locked Cargo 驱动真实原生测试服务；未运行 Windows candidate 或 Actions。
