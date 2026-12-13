# P0-06-SCREENPLAY · 剧本工作区

从 `./screenplay` 导入 `ScreenplayStudio`。组件沿用桌面 `.studio` 的深浅主题与图标，放在有明确高度的工作区内。它使用宿主传入的剧本文档和保存服务。仓库入口已通过 NativeScreenplay 接入 Tauri、SQLite、原生恢复缓冲和关闭协调；该组件仍可使用独立宿主。

## 宿主接线

```tsx
<ScreenplayStudio
  key={leaseId}
  initial={script}
  host={scriptHost}
  characters={cast}
  references={references}
  files={fountainFiles}
  autoSaveMs={1200}
  onGuardChange={setScriptGuard}
  onClose={closeThisEditor}
/>
```

1. 宿主先完成旧工作区的输入法和保存检查，取得指向当前项目、作品、剧本文档和编辑会话的独立句柄。每次真正打开文档使用新的 `leaseId`。不把文档修订号当成 React 的 key。挂载时固定原始快照、人物列表、保存与文件适配器。切换作品前先处理草稿，禁止直接替换 props 或卸载。
2. `ScriptSnapshot` 要求 `kind='screenplay'`、三个有效 ID、非负整数修订、标题和至少一个元素。新建时由宿主提供第一个空白元素。每个 `key` 标识本会话中的一次展示。历史、只读引用和无法独立编辑的重复呈现由宿主标记 `readOnly`，未支持的容器或富文本应留在原服务中，禁止有损降级后写回。
3. `ScriptHost.save` 的请求携带 `kind / projectId / workId / documentId / expectedRevision / commandId / lines`。请先复核项目绑定、权限、文档类型、人物归属、编辑权、来源与修订。在一个事务中写入内容、顺序、谱系、历史和命令收据。成功时回传同一组身份、同一命令 ID 及 `revision = expectedRevision + 1`。不要复用当前只接受小说纯文本的 `save_document`。
4. 写入结果不确定时，相同请求使用相同键重试。改稿或撤销后须由 `checkReceipt` 只读核对原命令。只有原命令确定未提交且原基线仍有效时返回 `null`。无法确认时拒绝 Promise。版本冲突或键复用错误锁住当前会话写入。命令未决时保持保护，另存交换文件不清除脏标记。
5. `onGuardChange` 上报 `dirty / busy / pending / composing / revision`。请把前四项接入桌面的换作品、关窗、退出和崩溃恢复协调。任何一项为真均应先交还编辑器处理。仅在用户明确放弃或确认保存后响应 `onClose`。宿主保留原生恢复缓冲职责。需要自动保存时传入正值 `autoSaveMs`，最短间隔 250 ms。省略时为手动保存。错误和未决请求不会在后台反复重试。
6. 启用工作区时，宿主应暂停小说快捷键路由，尤其是捕获阶段的全局命令。保持独立正文控件和编辑会话。原生入口现按 Document.id 和文档类型分派小说与剧本，支持同作品多份活动文档；剧本恢复协议见 apps/desktop/CREATIVE_RECOVERY.md。

## 结构投影

依据[正文详细设计 §8.3–8.4](https://chatgpt.com/space/page_1b38f4bc4318819191119b4bd339072c)、[冻结字典](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21)、[ADR-010](https://chatgpt.com/space/page_6ff1513aa2988191bbf2971ef4965604) 及[SQL 专项 §19](https://chatgpt.com/space/page_5d6e8328428881918d7ded1db1c10a91)。

| 工作区字段 | 宿主对应关系 |
| --- | --- |
| `workId / documentId` | 有效 Work 下的 Document，允许不绑定故事节点。剧本、小说、内容变体和历史修订分别识别。 |
| `key` 与数组顺序 | DocumentItem 的一次呈现和文档顺序。宿主维护视图键与 DocumentItem、独立 ContentBlock 或 VariantItem 的作用域映射。场号、行号、名称均无身份含义。 |
| `kind / text / scene / speech` | 受支持 ContentBlock 的剧本字段。对白的 `characterId / characterNameSnapshot / delivery / text / parenthetical / dialogueType` 分别对应人物身份、台本名快照、说话方式、正文、表演提示、对白类别。角色按有效 ID 明确选择。 |
| `sourceKeys` | 拆分或合并时引用的来源展示键。新段键不能充当持久块 ID。服务保留源块、分配新块并按操作记录 ContentBlockRelation，复核编辑权、所有权与重复呈现。 |
| `readOnly` | 引用默认只读。需要写时复制时，由原生服务完成并发布新快照。 |
| `references` | 可选的只读联查。宿主用剧本 DocumentNodeLink、标题展示键和 StoryNode.id 提供 placements，并附同 Work 的小说 StructureView、选定的模板 levelId。场序移动不改故事树。 |

联查按标题实例键和明确的节点身份进行，一个节点可指向多章。归档章节只显示，归档节点不参与跳转。宿主的 `inspect` 接收剧本与结构修订、模板、层级、节点及可选章节身份，在定位前再次核验。没有骨架时省略 `references` 即可。保存后用新修订重新提供关联投影，避免用旧位置跳转。

## 编辑和文件交换

- Enter 智能换段，Shift+Enter 在段内换行，Tab 与 Shift+Tab 切换适用元素。Alt+上/下跳到相邻段落，Esc 从正文回到工具栏。Ctrl+Z、Ctrl+Y 或 Ctrl+Shift+Z 撤销及重做，Ctrl+S 保存。
- 支持场景标题、动作、人物、对白、表演提示、转场、画外音与画外对白。手动场号随场移动，重复场号有提示。场前文字保持独立。阅读及 A4 预览可回到原段落。实际打印需要宿主处理外层滚动区域、纸张与打印服务。
- [Fountain 语法](https://fountain.io/syntax/) 只覆盖已实现的文本子集。中文人物可用 `@姓名`。粘贴后先预览，确认时整体追加到末尾，可一次撤销。可选的 `files.read` 返回解码文本或取消时的 `null`，`files.write` 只在另存新文件已确认成功时返回 true。宿主负责文件选择、字符集、大小和防覆盖。省略这两个接口时仍可粘贴或复制。
- Fountain 不包含内部 ID、谱系或项目权限。匿名或无法确认说话人的对白可按动作保留并提示。注释、隐藏段落、双人对白等未支持语法可能按原文字面保留。交换文件可能含这些文字，分享前需检查警告。请勿将交换文本当成项目备份。

## 验证方法

在 `apps/desktop` 使用现有锁文件和工具链。测试页仅在独立的本机回环测试地址挂载合成宿主，包含模拟回执丢失和延迟保存。脚本使用无头 Edge，指定 `VSS_SCREENPLAY_SHOTS` 可保留截图。

```powershell
pnpm typecheck
pnpm exec tsc --ignoreConfig --noEmit --strict --target ES2022 --module ESNext --moduleResolution bundler --jsx react-jsx --types vite/client,node tests/screenplay-host.tsx
pnpm exec vitest run src/screenplay --maxWorkers=1 --no-file-parallelism
node tests/screenplay-flow.mjs
```

以上验证覆盖内存宿主和浏览器。原生持久化、跨进程恢复、真实输入法、多显示器 DPI、真实打印及外部剧本软件互操作须在接线后验证。回退时先撤销宿主入口，再移除本目录及这组专用测试。此模块没有迁移或权限配置变更。

`ScriptHost.stageDraft/clearDraft` 是可选的原生恢复适配器。原生宿主使用串行缓冲队列；清理等待已派发写入结束，并阻止旧编辑 lease 再创建缓冲。`closeRequest` 将原生关闭请求送入相同的保存/二次确认丢弃路径。单独使用内存宿主不会因此获得原生恢复保证。
