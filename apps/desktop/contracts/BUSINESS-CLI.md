# Development 桌面业务 CLI

同一 Windows Development 可执行文件在 `--cli` 模式从标准输入读取一份 UTF-8 JSON，最多 64 KiB。标准输出是一行 JSON。请求和回执格式见 [业务 CLI v1 schema](business-cli-v1.schema.json)。

```powershell
'{"schemaVersion":1,"environmentId":"development","command":{"type":"status"}}' | & $exe --cli
```

- `status` 返回接口版本和授权方式，无须打开项目。
- `listProjects` 经 Windows 原生确认后读取本机最多 20 个最近登记的开发项目，输出标题和登记 ID。
- `listDocuments` 通过项目 ID 打开有效本机登记，在同意后输出活跃作品的文档标题、ID 与修订。项目目录只在本机确认框显示。
- `previewRename` 核对项目 ID、文档 ID 与拟定标题，以只读方式返回当前文档信息和规范化后的标题。
- `rename` 提交同一项目和文档的拟定标题、预览修订与全新命令 ID。确认框显示当前标题、拟定标题、修订及稳定标识。取消后退出。
- `recoverRename` 接收同一个 `rename` 请求的载荷、基准修订和命令 ID，重新取得本机授权后只查封存结果。没有收据时返回 `null`。

任何请求都使用 Development 下当前 Windows 用户的原生登记路径。原生句柄和 SQLite 项目锁绑定目录、数据库与登记中稳定的用户标识。登记仅决定可尝试打开的项目。用户逐次同意后，进程内授权才绑定本次打开代次、动作、文档快照与载荷。CLI 没有路径、SQL、actor、跳过确认或授权令牌参数。读取失败、绑定变化、授权撤销或版本需要升级时停止。已登记但在另一个写作窗口打开的项目遵循相同项目互斥锁。

改名只修改该 Document 的标题和修订。传统未分章文档会同步唯一正文块的修订计数，原始字节、正文块身份和正文修改时间保持原样。D10 收据与操作、编辑会话和文档在同一事务提交，命令摘要的来源为 `desktop_cli`。操作保存 `source=system` 和明确的 `origin=desktop_cli`。同一请求确认后可回放原密封结果。重新授权的回放不会将文档改回旧标题。文档改名元数据在正文历史中不生成一个稿件版本。

标题去掉首尾空白后最多 100 个 Unicode 标量，和桌面写作标题使用同样上限。控制字符、双向控制符和显式换行非法。原始 JSON 解析拒绝重复字段和修订上的浮点写法。

退出码 `0` 表示请求完成，`2` 表示信封无效，`3` 表示授权失败，`5` 表示修订或幂等冲突。其他业务失败返回 `4`。无法输出响应时返回 `70`。提交结果未知时可通过相同命令重新取得授权并回读收据。

Windows 实机验证在独立合成项目使用与桌面启动相同的 `--exercise=<UUID>`，它只选择开发应用已创建的隔离登记目录。运行 `listDocuments` 和 `previewRename` 并取消原生确认，检查标准输出没有标题。批准预览并执行改名，验证文档标题、成功修订、正文及收据。再次执行同一请求，核对封存结果与一次写入。撤销测试登记或替换隔离测试数据库身份后，旧请求无法继续。仅在测试中操作合成目录。

## 批量章节替换

1. 通过 `listDocuments` 取得文档 ID。以同一项目 ID 与文档 ID 调用 `listBatchChapters`，在原生确认后取得活动章节及当前文档修订。
2. 调用 `batchPreview`，在 `draft` 中提交 `projectId`、新生成的 `batchId` 和 1 至 12 项替换。每项包括唯一 `commandId`、`documentId`、`chapterId`、`expectedRevision`、完整 `find` 和完整 `replace`。同一文档内的项使用同一基准修订，每章对应一项。每个片段最多 160 个 Unicode 标量，按原始 UTF-8 字节匹配一次。空 `replace` 表示删除。控制字符和多义匹配会被拒绝。
3. 保留原生返回的整个计划。它包含原提议、每项的行和 UTF-8 字节偏移、源正文与替换后正文的 SHA-256，以及覆盖整份计划的指纹。`difference` 展示同一行命中处的前后变化，两侧各最多 24 个 Unicode 标量，标记是否省略上下文和原始行尾。用 `batchApply` 提交 `selection.plan` 和选中的 `selection.selectedCommandIds`。原生确认逐项展示从当前文稿复核的差异、完整替换片段、目标 ID 和基准修订，空格与制表符用独立符号表示。取消任一确认会取消本次全部提交。
4. 保留同一 `selection`。若提交响应丢失或状态未知，以 `batchRecover` 再次取得本机授权并回读原封存结果。`notCommitted` 表示该选中集没有收据，此时可以按原请求重试。`replayed` 表示返回既有收据。调整选中集可能需要刷新计划并使用新命令 ID，尤其是同一文档已有选中项提交时。

运行时会重新校验项目、每项原始内容与文档修订。受影响文档的任何未处理检查点会阻止整批提交。同一文档的已选项依次递增文档修订，各章节独立递增其正文块修订。同一作品下的多个独立小说文稿可以同时入批，分别使用各自的标识、章节和修订链。可编辑目标是独立正文编辑器认可的活动小说章节，剧本、归档章节、变体正文及组稿视图不在此操作的范围内。

已选修改、历史和 D10 收据共享同一事务 ID。每项拥有自己的操作分组和主操作，批次 ID 与选择指纹关联这些分组。历史以 `Codex 批量修改` 显示来源。响应为 `#/$defs/batchReply`。每张封存收据中的 `resultJson` 按 `#/$defs/batchResult` 解析，回放时保留原结果字符串。`BATCH_PREVIEW_MISMATCH` 表示计划内容与指纹不符，`BATCH_EXACT_MATCH_REQUIRED` 表示当前片段不存在或不唯一，`BATCH_DRAFT_PENDING` 表示需先处理桌面恢复草稿。三种情况返回退出码 `5`。批处理在本机执行。

当失败明确落在某一项，错误响应的 `failedItem` 给出命令、文档和章节 ID，以及从零开始的 `index`。预览使用草案顺序，提交使用预览中已选项的相对顺序。原生弹窗签发的是一次性进程内授权。登记在确认后改写或被其他文件替换时，当前授权失效。提交期间登记文件保持只读共享锁。执行已经成功的同一批次会请求回读权限并返回原收据。

预览指纹是 RFC 8785 JCS `['vss.codex.batch.chapter-replace.v1', 'development', draft, snapshots]` 的 UTF-8 SHA-256。选择指纹以相同方式计算 `['vss.codex.batch.selection.v1', previewFingerprint, selectedCommandIds]`，其中命令 ID 按预览项的原顺序排列。两个指纹均为小写十六进制。

Windows 合成验收可在独立项目的同一文档创建三章，保存明确字符串并关闭桌面项目。通过上述请求预览三项，选择前两项，在第二个原生确认框取消并回读 `notCommitted`。再次批准两项后核对两章正文、第三章原文、两条连续修订及两个共用事务 ID 的 D10 收据。执行相同请求并比较封存字符串和收据数。另行预览一个未提交的批次，用桌面编辑器保存另一处修改，再提交旧预览并核对修订冲突及当前正文。

实机回归可在 `apps/desktop` 用 `node tests/writing-smoke.mjs <开发版 EXE> <证据目录> --cli-batch-edit` 运行。该场景使用同一隔离作品的两个独立小说文稿，演练取消、提交、回读、原生编辑器重开及陈旧计划拒绝。

## 小说章序

以 `listBatchChapters` 读取指定文稿的活动章节和修订。以下请求以合成标识展示如何拆分正文。偏移量使用和桌面正文输入框一致的 UTF-16 光标单位，换行折算为一个单位，实际落盘保留两侧原始字节。

```json
{
  "schemaVersion": 1,
  "environmentId": "development",
  "command": {
    "type": "previewChapterStructure",
    "draft": {
      "projectId": "10000000-0000-4000-8000-000000000001",
      "workId": "10000000-0000-4000-8000-000000000002",
      "documentId": "10000000-0000-4000-8000-000000000003",
      "chapterId": "10000000-0000-4000-8000-000000000004",
      "expectedRevision": 3,
      "commandId": "10000000-0000-4000-8000-000000000005",
      "action": { "kind": "split", "title": "雨后", "offset": 12 }
    }
  }
}
```

- `create` 接收 `title`，在指定章节后新建空白章节。
- `move` 接收 `index`，将指定章节移到从零开始的活动章节序号。归档章节保留原有相对位置。
- `split` 接收 `title` 和 `offset`，新建右侧章节。必须选择有效的内部字符边界。
- `merge` 接收 `previousChapterId`，仅当它仍是所选章节的活动前章时才将两章按原始字节顺序拼接。所选章节归档，保留原身份。

预览需要一次本机同意，返回稳定章节与正文块标识、位置、字节长度和摘要。将原样返回的 `plan` 传给 `applyChapterStructure`，一次只确认一个结构操作。原生窗口显示具体目标、动作、结果摘要和计划指纹。受影响文稿的未处理恢复草稿以及计划内容或修订的变化会阻止提交。

提交与桌面章节操作共用版本、结构撤销、书签和批注记录。若响应丢失，将同一 `plan` 传给 `recoverChapterStructure`，在重新授权后读取原封存收据。该操作返回 `replayed` 或 `notCommitted`。合并之后即使源章节已归档，只要所属文稿仍处于可读范围，原收据仍可核对。

实机回归入口为 `node tests/writing-smoke.mjs <开发版 EXE> <证据目录> --cli-chapter-structure`。

## 核对批量结果和整批撤销

保留 `batchApply` 当时使用的完整 `selection`。在 Windows Development 界面关闭项目，按前述标准输入方式发送 `batchReview`。本机授权只允许核对原批次的收据、文档与章节身份、当前修订和草稿状态。回包不包含正文或标题。尚未提交时返回 `notCommitted` 和空列表。已经提交时返回 `reviewed`，按原计划顺序列出选中项。

| 项目状态 | 含义 |
| --- | --- |
| `ready` | 原批次最后一次文档修订、正文块、内容摘要和精确字节位置都能核对 |
| `contentChanged` | 现有内容和批量修改后的摘要不同 |
| `revisionChanged` | 作品、文档或块的版本状态变化，包含正文看起来相同的情况 |
| `pendingDraft` | 同一文稿有待处理的草稿，包含相邻章节的草稿 |
| `revisionLimit` | 当前修订无法容纳全部新记录 |

仅当所有选中项都是 `ready`，回包才会给出 `canRevert=true` 和 `reviewFingerprint`。同一文档的多章对照最后一项的文档修订。缺失目标、跨项目、收据不完整或角色不符直接报错。核对指纹不授予写权限。

以下 PowerShell 片段在调用方内存中构造命令。变量 `$selection` 来自原请求，`$checked` 是同一原请求的 `batchReview` 成功回包。每个命令仍分别封入版本 1、环境 development 的业务信封，单次请求上限 64 KiB。不要把包含原文的请求写进命令行参数或公开日志。

```powershell
$review = @{ type = 'batchReview'; selection = $selection }
# 在本机核对 review 的输出后继续
if (-not $checked.ok -or -not $checked.result.canRevert) { throw '无法整批撤销' }
$undo = @{
  selection = $selection
  reviewFingerprint = $checked.result.reviewFingerprint
  batchId = [guid]::NewGuid().ToString()
  commandIds = @($checked.result.items | ForEach-Object { [guid]::NewGuid().ToString() })
}
$submit = @{ type = 'batchRevert'; request = $undo }
$recover = @{ type = 'batchRecoverRevert'; request = $undo }
```

撤销以计划中的选中顺序分配全新命令 ID，要求完整撤销当时提交的选中集。原生对话框逐项显示作品、文稿、章节、恢复前后差异和校验摘要。取消任一项都会取消整批。全部确认后重新锁定项目登记，在同一立即事务中复核当前状态和确认内容，以原偏移反向应用并校验原文字节摘要。即使当时替换成空串或与其他段落相同的文字，也不会查找另一个相似位置。新的章节操作共享一个事务，保留原历史。版本历史分别展示“Codex 批量修改”和“Codex 批量撤销”。

已提交结果为 `committed`。响应丢失时，用原封不动的 `$undo` 调用 `batchRecoverRevert`，确认只查收据。已提交返回 `replayed`，未提交返回 `notCommitted`。原请求重试需再次授权。回放只读收据，作者后续编辑保持原样。新收据中的 `reverts_batch_id` 和 `reverts_selection_fingerprint` 标明来源。请求及响应结构分别见 `batchRevertCommand`、`batchReviewReply` 和 `batchReply`。使用 `--cli-batch-edit` 交互场景验证 Windows 原生协议，包含第二项取消、独立文稿保护、回读和重开。
