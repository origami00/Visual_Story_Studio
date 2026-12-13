# 使用 Codex 核对写作节点

开发版通过 `vss-desktop-dev.exe --cli` 从标准输入接收一条 JSON 请求，通过标准输出返回一条 JSON 响应。先关闭该项目的编辑窗口，让命令取得项目互斥锁。在同一个 Windows 桌面上核对并确认原生弹窗。每次请求单独授权，取消时退出码为 `3`。

以下标识均为合成示例。先用 `listProjects` 获取项目 ID，再用 `listDocuments` 获取其作品 ID 和文档 ID。

## 查找作品节点

```json
{
  "schemaVersion": 1,
  "environmentId": "development",
  "command": {
    "type": "listStoryNodes",
    "projectId": "10000000-0000-4000-8000-000000000001",
    "workId": "10000000-0000-4000-8000-000000000002"
  }
}
```

成功响应在 `result.nodes` 中返回节点 ID、父节点 ID、结构级别、同级顺序与节点修订。每页最多 48 个，按 ID 分页。把 `nextAfterNodeId` 的值作为下一次请求的 `afterNodeId`，直到得到 `null`。若翻页期间 `work.revision` 改变，重新从第一页读取。

## 核对节点及已关联的文稿

```json
{
  "schemaVersion": 1,
  "environmentId": "development",
  "command": {
    "type": "inspectStoryNode",
    "projectId": "10000000-0000-4000-8000-000000000001",
    "workId": "10000000-0000-4000-8000-000000000002",
    "nodeId": "10000000-0000-4000-8000-000000000003",
    "documentId": "10000000-0000-4000-8000-000000000004"
  }
}
```

`documentId` 可省略。提供时，`result.document` 给出该作品内指定文档的当前修订和可恢复草稿标记，文稿关联只检查这一份文档。如果节点并未关联所选文档，`documentLinks.items` 为空。同一作品下的其他文稿或剧本各有自己的文档标识。

`result.collections` 提供以下可复核证据。

- `documentLinks`、`chapterPlacements`、`variants`、`variantBlocks` 和 `namedRevisions` 提供文稿、内容块及历史版本的标识和修订。
- `presentations` 提供事件在节点中的呈现记录和揭示顺序。`nodeRelations` 与 `eventRelations` 给出明确记录的一跳关系。`appearances` 记录出场，`stateChanges` 给出同事件的状态定义标识和生效时间位置。
- `eventTimes` 给出事件发生的世界、时间线、历法、精度和局部数值。`timeRelations`、`timelineTransfers` 与 `causalLoops` 给出各自记录的时间关系、世界线转移和因果环成员。局部刻度只在同一时间线、同一历法中有比较意义。
- `assetLinks` 列出明确连到作品或关联文稿的素材，也列出当前节点、其呈现事件、明确出场人物、引用设定及分镜卡的固定版本。作品或文稿原有的逻辑引用不推测具体版本，版本字段为空。
- `maps` 保留通过设定引用的地图，并投影节点、呈现事件和出场人物的明确标注。每个活动标注关系一条，可按 `linkId` 区分同一地图上的不同关联。仅通过设定匹配且没有显式标注关系时，标注字段为空。`boardPins`、`shots` 和 `shotAssets` 提供分镜与镜头的固定素材版本。可用状态来自数据库中的记录，取证前应在编辑器中复核磁盘资产。

每个集合最多 24 条，`truncated: true` 表示省略了后续记录。响应总量超限会返回 `RESULT_LIMIT`。该接口返回有限元数据，正文、完整历史快照、路径、日志及状态值留在本机相应的编辑视图。

记录 `result.fingerprint` 与 `result.revisions`。重复同一请求可比较返回的证据是否变化。指纹覆盖本次返回的有限元数据，适用于核对快照，`batchPreview` 仍需为待修改章节生成独立的修订和审批指纹。损坏、失配或归档的目标按现有项目约束拒绝，失败不会返回查询行。

供程序校验的请求、响应和错误格式见 [业务 CLI v1 JSON Schema](./business-cli-v1.schema.json)。
