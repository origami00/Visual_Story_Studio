# P0-06-EDITOR / D02, E01

## 2026-12-29 R3 · 通读、校对与修改建议

P0-06-READER-EDIT、P0-06-MANUSCRIPT-PROOF、P0-06-ANNOTATION-REVIEW 和 P0-06-EXPORT-REVIEW 处于 `validation`。操作步骤见[从通读到交稿](README.md#从通读到交稿)。沿用 Development 项目格式 028。

### 阅读定位

- 主阅读、对照阅读和参考窗格按文稿分别记录章节、段落和滚动进度。遇旧记录时核对章节归属。只在明确点「回正文修改」或阅读区按 `Ctrl+Enter` 时转到主编辑器。跨章选区、章名、未完成的输入法组词或变动的原稿都不能直接套用选区。
- 以编辑器统一换行后的 UTF-16 偏移定位，拒绝截断组合字符。没有选区时取首个可见正文行。跳转前完成保存和原生回读，核对项目、文稿、章节、修订与原文。等待期间切换阅读模式、章节或关闭窗格使原跳转失效。回到主窗格还会复核实际挂载的正文。
- 行列跳转、搜索、批注、阅读和校对共用 `revealOffsets.ts`。调用方先验证身份、文本和范围。定位不发送输入事件。改字号与滚动发生在同一帧时，尊重最新滚动位置。

### 文稿校对

`proofreading/` 在本地 Worker 中处理当前文稿的在写章节。支持六类规则。校对不替换文字，不把文稿上传到外部服务，也不保存疑点列表。

| 检查 | 判定范围 |
| --- | --- |
| 相邻重复段 | 两段非空正文去掉首尾空白后完全相同，至少 6 个 Unicode 码点。单章检查也核对上一在写章的结尾，空章截断前后对照。 |
| 成对符号 | 按章检查中文引号、书名号、全角圆括号、直角引号和方头括号。中文双引号允许分段续引。 |
| 标点连写 | 连续两个或更多 `，。、：；`。有意停顿由作者判断。 |
| 行尾空白 | 半角、全角、不换行空格与制表符，在预览中显示对应记号。 |
| 特殊字符 | 零宽空格、BOM、软连字符、替换符和部分控制字符。 |
| 待补标记 | `【待补】`、`【待定】`、`【待改】` 或 `[TODO]`，英文忽略大小写。 |

单次送入线程的正文上限为 16,777,216 个 UTF-16 单元，包含跨章比对的上一章。每次最多列出 2,000 处，每页 30 处，成对符号嵌套上限 128 层。超限时会提示，不把不完整的检查说成没有问题。超过 160 个 UTF-16 单元的疑点只定位开头。行列按码点显示，空行计入，自动折行不计。

「继续校对」在同一修订按章节、规则和范围恢复具体疑点，避免同一位置出现两类疑点时串项。修订变化后清空略过记录，从新稿中靠近上次位置的疑点继续。切到其他文稿、结束校对或关窗后清除本次会话。「写修改建议」仅适用于长度合规且有可见正文的摘录。提交与重试规则见[批注说明](ANNOTATIONS.md)。

### 定向验证

在 `apps/desktop` 下运行 `pnpm test --maxWorkers=2 src/readerEdit.test.ts src/proofreading src/reader`。使用新建的合成项目依次运行 `node tests/studio-reader-edit.mjs`、`node tests/studio-reader-edge.mjs`、`node tests/studio-proofreading.mjs`、`node tests/studio-proof-suggestion.mjs`、`node tests/studio-proof-edge.mjs`、`node tests/studio-review-loading.mjs` 与 `node tests/studio-line-jump.mjs`。构建版先执行 `pnpm build`，再设置 `VSS_STUDIO_DIST=1`。Chromium 中模拟的输入法和关窗仍需在 Windows WebView2 实测。

## 2026-12-29 R2 · 续写与逐处替换

P0-06-WRITING-RESUME、P0-06-REPLACE-HITS 处于 `validation`。本批沿用当前项目格式 028。操作入口见 [试写说明](README.md#回到停笔处)。

- `writingPosition.ts` 只保存当前活动正文窗格的单个光标与视口，按项目隔离。使用 LF 视图校验长度和 UTF-16 偏移。行列跳转与状态栏按 Unicode 码点计列，从 1 开始。跳转及重开时只接受完整字素之间的插入点。调整字号时，原本可见的光标保留在视口内，主动滚离的光标不会拉回视口。检查脚本为 `node tests/studio-writing-resume.mjs` 与 `node tests/studio-line-jump.mjs`。
- `workSearchSelection.ts` 按章管理包含或排除的原始命中序号。全章选择沿用原请求和历史回执。预览与原生事务均核对原始文稿，前端在接纳结果前按所选位置核对正文。检查脚本为 `node tests/studio-replace-hits.mjs`。
- 草稿对照与搜索定位按需加载。草稿未决时禁止编辑。若模块不可用，仅能保留草稿返回项目库。检查脚本为 `node tests/studio-writing-load.mjs`。

## 早期开发记录

状态 `review`。云端接续只使用合成资料，沿用 Frozen V1.1 与 ADR-007/008/009/010、原始 schema 004。未修改迁移、锁文件、依赖或浏览器正文持久化。

跨章查找使用独立 worker、LF 视图与原文偏移，确认章节、命中数量、原文 SHA-256 和文档 revision 后才调用原生事务。Tauri 通过当前活动 Project 的原生绑定鉴权，Rust 再核对归属、版本、摘要和真实匹配。每章替换前保留保护版本，批量提交与收据同事务，失败重试保留命令键。未确认结果不替换编辑器状态。混合换行拼接避免独立 CR/LF 被折叠，并把边界补字节计入增长预算。

连续阅读和对照只读取当前作品正文。字体、行距、宽度和阅读位置是本机偏好；编辑器在阅读时保留挂载，正文仍由既有自动保存与关闭保护管理。回到写作或查找时重新激活正文。

写作统计的文稿存量可包含未保存输入，界面明确标注。目标仅存本机偏好。今日和本次打开的增删量来自只读 `writing_activity`：核对当前 Project/Work/Document/revision，在同一 SQLite 快照从当前正文反向验证历史，每次保存与不可变请求摘要绑定，恢复与保护快照绑定；不接受渲染器正文或增量计数。批量替换、恢复、结构调整不计入写作量。完整空记录显示 0；缺失、篡改或不支持的链返回错误并显示未知，不能当作 0。字符口径与 ECMAScript 空白集一致，包括 BOM、补充平面汉字和组合字符。

Linux 实际验证：离线 frozen pnpm install；typecheck；Vitest 117/117；production build；`test-core project::replace` 5/5；`test-core activity` 5/5；完整 core 19/19；随后增加的最小增量防膨胀回归在 activity 5/5 中通过；`node tests/writing-stats-flow.mjs`（系统 Chromium，模拟原生计数响应）覆盖存量、未知/零、会话起点、目标保存/失败/重开、关闭保护、隐私、日期、过期/迟到结果、作品切换和窄屏。浏览器流程不是 Windows 原生验证。

待 Windows：完整 Tauri 构建与真实 WebView2 流程；现有 `project::replace::tests::desktop` 的事务回滚、幂等重开和逐章保护版本恢复；原生未保存关闭/IME；实际统计与磁盘收据对照。活动统计当前为每个保留章节回溯历史，长篇多章节/大量操作需要实机性能验证；不满足性能要求时应增加受验证的分页或原生缓存，不能信任浏览器累计量。批注、书签和其他分支的导出/备份/关窗变更未接入。


布局模板沿用 7c28532 的预览、显示隐藏区域说明、保存/切换/删除和旧偏好兼容。切换按区域类型复用 React key，固定正文保留挂载；原生关闭在模板对话框关闭前被拦截，输入法组词期间不能提交模板。`node tests/layout-templates.mjs` 已在 Linux Chromium 运行通过 UI-AT-07/09（合成 Desk + Manuscript），不代表 WebView2。


`node tests/editor-integration.mjs` 已在 Linux Chromium 使用完整 Studio、真实 Worker/Writer 和仅内存 Tauri 合成响应通过：确认章节/原文 SHA/计数、原生提交后丢响应的同键重试、自动保存使查找快照失效、跨章命中定位、阅读保留同一正文 DOM、布局关闭保护、命令面板打开统计、失败保存的关闭保护及正文不进入偏好。另增加原生统计防膨胀检查：即使前后正文与不可变请求摘要均正确，也拒绝把增量扩展到相同前后缀来虚增写作量。
