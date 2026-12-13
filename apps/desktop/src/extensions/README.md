# 离线声明式扩展 · Development

扩展声明使用 UTF-8 JSON，文件名以 `.vss-extension.json` 结尾，最大 64 KiB。安装通过原生文件选择，默认停用。启用时，用户为已检查的确切版本授权读取当前已保存的单个普通正文（散文）章节。停用即时撤销授权。换装同一标识的较新版本后，用户需重新授权。

`contractVersion` 支持 `1` 和 `2`。版本 1 保留原有规则、声明摘要和执行顺序；新增规则需明确使用版本 2。同一标识的规则变更需提高 `version` 并重新安装、授权。`extensionId` 至少包含三个由英文小写字母、数字或连字符组成的标签，使用英文句点分隔。`version` 为稳定的 SemVer 版本，`hostRequirement` 为 VSS 版本区间。`publisher` 由声明作者填写。当前唯一能力是 `readSavedChapter`。

- `review` 接受最多 32 条规则。规则用 `literal` 匹配字面文本，或用 `maxLineLength` 检查 Unicode 标量计数。每条规则有独立的 `id`、`label` 和 `severity`（`advice` 或 `warning`）。字面匹配区分大小写。结果用从 1 开始的行号和字序定位，最多返回 500 条。
- 版本 2 的 `terminology` 由作者设置 `preferred`、1–8 个不重复的 `variants` 和 `matchMode`。每个写法最多 80 个 Unicode 标量、300 字节。匹配区分大小写，不做 Unicode 归一化；按起点优先、同起点最长且不重叠的写法扫描，统一写法中的较短别名不会再报出。`literal` 模式按字面匹配；`word` 模式排除紧邻字母、数字、下划线及受支持组合标记的命中，是受限字词边界，不是语言学分词。全部术语写法与字面规则合计最多 64 个模式。建议写法只展示，不替换正文。
- 版本 2 的 `pairedPunctuation` 接受 1–8 对不重复的显式标点：`() [] {} （） 【】 《》 〈〉 「」 『』 “”`。`acrossLines` 为 `true` 时在本章跨行配对，为 `false` 时逐行配对。最多检查 256 层嵌套；超限停止该规则并明确标示未继续检查，不把未读后缀声称为缺失闭标点。不会猜测 ASCII 引号、英文撇号、代码或作者有意保留的符号。
- `formatPreview` 接受 `heading`（`none`、`plain` 或 `markdown`）和布尔值 `normalizeLineEndings`。正文预览为纯文本，用户可以通过 VSS 的原生保存对话框另存为 TXT。
- 两种操作都只接收原生校验过的保存版本，单章输入上限 2 MiB。脚本、网络或外部路径访问声明及未知操作在安装前会被拒绝。

术语扫描使用有限模式自动机；标点使用有界栈，均在原生服务中执行，无正则或脚本运行时。混合规则按正文位置、规则声明顺序展示；达到规则检查或结果限额时展示可核对的部分。纯旧规则沿用原有截断顺序。

合成声明示例见旧版 [extensions-review.vss-extension.json](../../tests/extensions-review.vss-extension.json) 和新版 [extensions-author-review.vss-extension.json](../../tests/extensions-author-review.vss-extension.json)。作者可修改声明文件后通过“文稿 → 本章扩展 → 选择扩展声明”安装。安装面板展示具体规则和读取权限。

每条结果附带稳定标识、正文摘要及 LF 视图下的 UTF-16 范围，最多选择前 160 个 Unicode 标量。点击“定位到正文”会重新核对确切声明版本、注册表版本、授权、项目、真实文稿 ID、章节和保存版本；写作宿主经过保存与输入法屏障后再次核对原生证据、全文摘要和目标文字。来源已变化或授权已撤销时保留预览并拒绝定位，作者可重开当前章节重新运行。定位只设置选区，不修改内容、链接或历史。

安装清单和授权记录保存到 Development 配置的 `extensions-v1` 目录。记录仅包含声明和权限状态。应用重开后按已保存的配置和当前 VSS 版本检查可用性。

专项验证：`cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml extensions -- --test-threads=1`；`pnpm --dir apps/desktop exec vitest run src/extensions/reviewLocation.test.ts --maxWorkers=1 --no-file-parallelism`；`CHROMIUM_PATH=/usr/bin/chromium node apps/desktop/tests/studio-extension-review.mjs`。独立 Chromium 测试仅替换合成声明选择、隔离注册表和项目生成器，预览、授权、保存及重开走真实 Rust/SQLite 服务；无新增生产 host 注册。Linux 测试不代表 Windows 句柄、Tauri 原生窗口或物理输入法验证。

2026-12-13 本机验证：扩展命名空间 13 个原生用例通过（含新增 7 个；独立 UI transport 默认忽略），定位证据 12 个单线程 Vitest 用例通过，合成 Chromium + Rust/SQLite schema 27 的 3 组场景、54 次 UI 请求通过。离线锁定安装、TypeScript、Vite 构建及 Linux `cargo clippy --tests -- -D warnings` 通过；构建主包 511.17 kB，仍有 500 kB 阈值提示。未重复运行完整产品测试或 Windows 原生门禁。
