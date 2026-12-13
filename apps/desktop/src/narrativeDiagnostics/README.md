# 第 28 批：高级结构与叙事诊断

状态：review，待Windows门禁与独立复核。已在主控提供的9434827上正常合入（含019与精确文稿路由）。没有新迁移、主依赖、作者内容写入或新的权威实体。

依据：[开发主计划](https://chatgpt.com/space/page_2b9805ca98f0819186836478b6a64855) 第27–34批、[全局V1.1](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da) D02/D04/D06/D08、[冻结实体字典](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21) §3/5/7/9。实施规则没有新增为冻结产品基线。Document 仅提供同Work真实上下文，不重新绑定正文和骨架。

## 宿主入口

```tsx
import {NarrativeDiagnosticsWorkspace} from './narrativeDiagnostics/NarrativeDiagnosticsWorkspace'
<NarrativeDiagnosticsWorkspace projectId={project.id} documentId={document.id}
 workId={work.id} onClose={close} onLocate={locateOriginalRecord}
 onDirtyChange={protectPlanningRequest} />
```

独立模态工作区，现已接入 Studio 的“故事 → 结构与叙事诊断”。宿主沿用已有保存流程后打开；本模块只检查已保存事实。可选initialFindingId。onDirtyChange仅保护在途定位请求；定位前重新核对，释放保护后调用onLocate，不代表作者内容待保存。

onLocate(location, confirm?) 的可选异步 confirm 会重新核对整条原生证据；宿主在正文保存和输入法屏障后调用它，返回null即停止导航。已有单参数回调仍兼容。StoryWorkspace 的可选initialLocation/initialWorkId使用实际记录ID；main.tsx沿用writer.select(documentId,after,confirm?)，保存后再检查会话、输入法和待保存状态。节点、伏笔和正式出场打开D02，曲线/弧光/事件呈现打开现有领域工具，并显示、聚焦具体记录。已归档节点仅打开归档视图，不自动恢复。

DiagnosticLocation：kind/id/projectId/workId/archived，及可选nodeId/eventId/characterId/seriesId/clueId。kind为node、clue、event、characterArc、stateChange、curveSeries、curvePoint、eventPresentation、sceneCharacter、incitingIncident。ID均为实际身份；激励事件档案用event_id主键。有nodeId时archived表示该节点导航上下文已归档，宿主应打开归档视图，不自动恢复。

缺失评分不虚构CurvePoint，以curveSeries+seriesId+精确nodeId定位；同系列不同缺失节点有不同targetKey。多个呈现逐条定位。StateChange仍属项目级人物事实，位置不把它改派给节点。

## 原生 API

- read_narrative_diagnostics({projectId,documentId,workId}) -> Report。
- recheck_narrative_diagnostic({request:{projectId,documentId,workId,snapshot,findingId,targetKey}}) -> {report,status,location}。

Report含ruleset/snapshot/checkedAt、5个来源状态、计数定义和可解释观察。structure/events/arcs/curves/alignment的ready/unavailable/invalid分别表示已检查、格式尚未提供、未通过原生校验。未校验资料不当作空数组成功；没有观察不代表故事完成。

重查用新读事务重新生成报告。current且targetKey仍属原finding才给location；changed/resolved仅返回新报告，不直接跳转，要求作者核对新证据再定位。resolved表示原观察变化或不适用，不表示质量通过。伪造目标、串项目/作品/文档会拒绝。

## 规则和事实边界

- 场景卡仅在部分规划已填写时指出其余空白，不要求每个节点填写。伏笔保留稳定ID和回收节点；开放、归档回收、同级提前回收都是观察，提前揭示不等于世界时间错误。
- 当前Work事件只按活动EventWorkLink取数。无关系是可核对事实，不要求所有事件连接。已确认causes的强连通组用迭代算法列出，允许环存在，不套用DAG禁令，也不宣称验证了时间闭环。
- 只用当前Work的CharacterArc，并按本作品已用事件选取StateChange依据。生效世界/时间线/原始时间标签分开保留，不按创建时间排序，不用弧光覆盖状态历史。
- 曲线复用D08原生provenance。缺失不是零，过期派生点排除于走势。只比较同系列相邻可信的真实直接子节点，最大相邻变化以作者量表跨度归一化；先缩放以支持极大有限量表。不跨缺口连线，不跨指标强制比较。人工锁定不是质量评分。
- 019沿真实Presentation→EWL/event和Node，联查独立正式出场、激励档案、触发事件的本作弧光状态与同node_id曲线采样。多个呈现不折叠；视角、主角、状态变化不自动制造出场；同事件不同世界时间事实分别显示，不推断呈现属于哪个世界时间。

输出为观察、证据和作者问题；没有强制评级、自动修复、AI补写或正文语义分析承诺。作者可保持留白、倒叙、环与缺失评分。

## 一致性与兼容

一个SQLite读事务读取全部来源，通过transaction内窄适配器复用原生校验，避免嵌套事务。D02复用节点/模板/伏笔关系和tree::validate，省略D03位置/正文关联及D02历史，因此支持多正文和剧本上下文。旧写入及封印字节未改。

snapshot是规则版本、真实上下文、可信读模型和来源状态的JCS SHA-256，checkedAt不入摘要。共享项目事实变化也可能保守地使报告过期。报告在内存派生，不写D10、数据库、文件或浏览器持久缓存；恢复就是重查，没有反向覆盖作者资料。超过两万观察明确停止，不截断后声称完整。

组稿与新版本兼容边界：Document仅提供实际归属上下文，原生读取不要求custom正文格式，也不读取正文、document_items或组稿选段。检查对象仍是当前Work的已保存骨架/事件/弧光/曲线/019事实；不声明重现旧组稿或正文版本当时的历史事实，也不把未选入组稿的节点当作正文遗漏。相同Document中的纯正文版本变化可能不改变事实摘要；新Document ID会改变摘要。未来组稿/节点剧本入口须传实际Document ID并在原生证据重核后导航，不能按Work ID猜文稿。

Runner库使用包根目录之外的共享源码。新增runner/build.rs显式跟踪共享src/database目录，避免切换分支后复用旧schema编译产物；没有改迁移、特征或依赖。

## 验证

迁基前7组SQLite通过，真实Chromium三组通过（精确定位、实际回收后阻止旧定位、只读重开/窄屏/键盘关闭）。0176575上typecheck、405Vitest、build通过。1af25e3上typecheck、411Vitest、build通过。最终019原生专项14 passed/1 ignored；忽略项已由真实Chromium四组显式驱动，前端9次原生请求（另有固定测试命令操作真实回收和重开）。019全量在1af25e3暴露已知上游presentations fixture重复执行DDL的问题，主控ecd9204已修正，组合基线后复核。

```sh
source /workspace/.vss-tools/vss-env.sh
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --tests -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml narrative_diagnostics::tests
cd apps/desktop
pnpm typecheck
pnpm test --maxWorkers=2
pnpm build
VSS_DIAGNOSTIC_EVIDENCE_IMAGE=/tmp/vss-narrative-diagnostics-review.png node tests/narrative-diagnostics-flow.mjs
CHROMIUM_PATH=/usr/bin/chromium node tests/narrative-diagnostics-studio.mjs
CHROMIUM_PATH=/usr/bin/chromium node tests/narrative-diagnostics-documents.mjs
node tests/studio-native-cleanup.mjs
```

专属Chromium以固定白名单操作临时合成项目，不能传路径或SQL；真实React invoke→Rust→SQLite，每次诊断/重查后断言无写入。Windows Tauri、NTFS和实体输入法仍需主控与Windows门禁；Linux证据不冒充这些结果。

本阶段原生提交5a560af，外置Runner输入跟踪ea154c2；专属截图/tmp/vss-narrative-diagnostics-review.png。Windows窗口、NTFS和真正安装包仍未在Linux运行。

Studio组合阶段基于0f981bc：typecheck、414 Vitest、build通过；独立narrative-diagnostics-studio脚本以实际schema21及54次原生请求通过四组验证：正文先保存与具体伏笔；缺失采样/已写评分/弧光/变化事实；独立呈现/激励档案/正式出场/归档节点；失效证据拒绝、SQLite重开、正文保持及关闭保护释放。反复打开已缓存领域工具时检出了外层dialog遮挡，现由外层showModal后挂载子工具解决，脚本已实际复验。该组合证据不替代Windows门禁。

精确文稿组合阶段基于9434827，正常merge为ef6c046：typecheck、426 Vitest、build通过；Linux正式cargo test全量157 passed/0 failed/10 ignored，包含诊断14项、D02多文稿旧历史与019两套fixture。忽略项保留原门禁，交互式诊断管道由上列独立Chromium脚本显式驱动。全量测试与Chromium按顺序运行，避免Cargo构建锁占满管道启动期限。

Clippy修复d450180将规则元数据收为内部Rule结构，没有lint忽略，输出契约及文字保持原值。Linux支持的cargo clippy --tests -- -D warnings通过；重构后原生14 passed/3 ignored，双稿种子单独以EOF启动1 passed、schema22、完整性验证通过。Linux的--all-targets按既有main.rs平台门禁拒绝构建正式Windows二进制，未放宽该门禁，也不宣称Windows GNU检查已在本树通过。启动与主断言不再被清理失败掩盖的独立测试提交9e18148；正常成功仍严格检查Rust子进程退出码。

最终同头Chromium+Rust+SQLite：narrative-diagnostics-documents三组全部通过，实际schema22、37次请求；同Work两份正文逐次读取核对，乙稿保存屏障、伏笔/缺失曲线/正式出场ID、D02跨文稿关联章节选择、实际SQLite重开均保持准确正文与版本。narrative-diagnostics-studio四组也全部重跑通过，实际schema22、54次请求，覆盖独立呈现/激励档案/归档节点、失效证据拒绝和关闭保护释放。双稿种子逐稿使用实际documentId，并选择原生返回的既有主版本；未放宽D02校验。公共Cargo缓存曾排队超过启动期限，本次改用专属vss-structure-target并在首次依赖编译后顺序复验；未以未启动尝试充作功能通过。

## P2-28：明确保存的伏笔闭合路径

规则集指纹更新为 `vss.narrative_observations.v2`。新增 `clue_closed_payoff_path`，仅核对当前作品活动节点之间明确保存的伏笔回收指向；每个相互连通组展示一条确定闭合路径和原始伏笔/目标节点证据。它不以结构顺序推断世界时间或阅读先后，反向但不闭合的路径不触发。文案明确允许作者保留回环、呼应、倒叙或平行叙事，不强制评级、改写、补写或解除关联。既有开放、归档目标与同级前序观察保持原规则。

复用已有原生快照重查和精确伏笔定位；作者在原面板明确重新打开/指定回收后可重新检查。没有新增DTO、DDL或D10写入。诊断范围单线程21通过、3交互transport忽略，严格Clippy通过。独立 `tests/narrative-diagnostics-clue-paths.mjs` 三组全部通过，schema25、38次浏览器原生命令，覆盖同名跨分支来源、双稿保存屏障、作者修改复核、旧证据拒绝及SQLite重开。没有重复全量测试。

详细规则、边界与命令见 [原生说明](../../src-tauri/src/narrative_diagnostics/clue_sequences.md)。
