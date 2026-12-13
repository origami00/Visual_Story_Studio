# P0-06-SCENES · 场序编排

从 `./scenes` 导入 `SceneBoard`、`fromStructure` 和 `toStructureMove`。把面板放在现有 `.studio` 下的有界区域。组件只持有选择、筛选、草稿和提交状态，不直接访问文件、浏览器存储或原生接口。

## 第七批的骨架数据

1. 用当前作品的有效模板选择一个表示场景的 `levelId`。作品尚未建立骨架时保留原写作入口。不要通过层级名称、末级标记或正文是否存在推断场景。
2. 把完整的 `StructureView` 传给 `fromStructure(projectId, view, levelId)`。活动节点按树的前序排列，同级使用原有 `order`。已归档节点不参与排序。每个有效节点可以没有正文，也可以关联多章。按 `link.id` 区分关联，已归档章节可见且不可跳转。
3. `structureOnly` 模式提供卡片、列表、筛选、章节定位和同级移动。没有场景详情的字段仅作显示适配，不可序列化回节点。历史视图和无写权限视图省略 `onCommit`。
4. 收到 `move` 时调用 `toStructureMove(projectId, latestLiveView, levelId, command)`。它核对作品、模板、版本、兄弟节点顺序及修订号，返回 `{ workId, expectedRevision, action }`。目标 `index` 按移除源节点后的活动同胞计算。由宿主创建原生命令 ID，同一请求失败重试沿用原 ID。原生事务须复核权限、模板、版本和归属。历史快照不能用作实时写入凭据。移动不改自定义正文顺序。

## 完整详情与伏笔

使用 `SceneBoardData` 投影当前作品与模板的全量活动节点。每次宿主读取或更新后发布新的不可变对象，`snapshot` 覆盖节点、可用关联及线索的有效版本。状态选项由宿主提供。人物和事件必须已通过作品关联校验。正文使用同作品的文档身份。章节定位另外提供 `chapterLinks`，通过 `onChapter` 交回宿主核验并定位。

- `edit` 只传可编辑字段。按原有 `StoryNode` 的身份、修订和现有元数据合并，保留未编辑属性与未知字段。人物、事件和文档 ID 集合表示关联意向，不能因此替换或去重已有的多次事件呈现、正文引用或正文块。
- `addClue` 由宿主给未结记录分配稳定标识。未指定回收场时没有关系目标。`resolveClue` 和 `reopenClue` 携带线索标识、两端节点及修订号。宿主按同作品 `StoryNodeRelation` 处理，允许倒叙、同端多条伏笔。重开一条不移除其他线索。具体持久化由原生层实现。
- `onCommit` 只在宿主确认写入后兑现，并发布更新后的 `data`。两者均到达前阻止重复提交。失败应拒绝 Promise，保留旧视图和当前输入。写入状态未知时先核对原请求。快照变化或写权限撤销时可复制未提交内容并明确放弃。
- `onProtectedChange(true)` 期间，宿主需阻止关闭面板、切换作品及退出。键盘快捷键路由须尊重输入法组词及面板内的 Ctrl+S、Ctrl+Enter 和 Alt+方向键。跨窗口、实际落盘与恢复由宿主另测。

## 验证

在 `apps/desktop` 执行以下命令。交互测试仅在内存中打包合成夹具，可用 `VSS_SCENE_BROWSER` 指定已安装的 Chromium 可执行文件，用 `VSS_SCENE_SHOTS` 指定截图目录。未设置时使用 Playwright 的默认无头浏览器，跳过截图。

```sh
node ./node_modules/typescript/bin/tsc --noEmit
node ./node_modules/vitest/vitest.mjs run src/scenes --maxWorkers=1 --no-file-parallelism
node tests/scenes-flow.mjs
```
