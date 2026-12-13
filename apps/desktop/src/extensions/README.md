# 离线声明式扩展 · Development

扩展声明使用 UTF-8 JSON，文件名以 `.vss-extension.json` 结尾，最大 64 KiB。安装通过原生文件选择，默认停用。启用时，用户为已检查的确切版本授权读取当前已保存的单个普通正文（散文）章节。停用即时撤销授权。换装同一标识的较新版本后，用户需重新授权。

`contractVersion` 当前为 `1`。`extensionId` 至少包含三个由英文小写字母、数字或连字符组成的标签，使用英文句点分隔。`version` 为稳定的 SemVer 版本，`hostRequirement` 为 VSS 版本区间。`publisher` 由声明作者填写。当前唯一能力是 `readSavedChapter`。

- `review` 接受最多 32 条规则。规则用 `literal` 匹配字面文本，或用 `maxLineLength` 检查 Unicode 标量计数。每条规则有独立的 `id`、`label` 和 `severity`（`advice` 或 `warning`）。字面匹配区分大小写。结果用从 1 开始的行号和字序定位，最多返回 500 条。
- `formatPreview` 接受 `heading`（`none`、`plain` 或 `markdown`）和布尔值 `normalizeLineEndings`。正文预览为纯文本，用户可以通过 VSS 的原生保存对话框另存为 TXT。
- 两种操作都只接收原生校验过的保存版本，单章输入上限 2 MiB。脚本、网址、外部路径和未知操作在安装前会被拒绝。

合成声明示例见 [extensions-review.vss-extension.json](../../tests/extensions-review.vss-extension.json)。

安装清单和授权记录保存到 Development 配置的 `extensions-v1` 目录。记录包含声明和权限状态，不含章节文本。应用重开后按已保存的配置和当前 VSS 版本检查可用性。
