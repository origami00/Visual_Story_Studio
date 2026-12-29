# Windows 导入文稿演练

P0-06-MANUSCRIPT-PICKER 使用开发版的系统选择器和临时项目。请在独立的 Windows x64 交互式测试账户中运行。需要本机固定 NTFS 磁盘、WebView2、Windows PowerShell 5.1、Python 3（可执行 `python`）和已安装锁定依赖的桌面工程。

从 `apps/desktop` 运行以下命令。先按[桌面构建说明](../README.md)把 `$exe` 设为本次构建的 `vss-desktop-dev.exe`，确认 `$env:TEMP` 是本地普通临时目录。请勿传入稿件、已有项目、同步盘或链接路径。测试会自动操作对话框，期间请勿手工选文件。

```powershell
node tests/writing-smoke.mjs $exe $env:TEMP --manuscript-picker
```

每次在 `vss-writing-<UUID>` 新目录下创建空白项目及独立的「合成稿件」文件夹。选稿助手只接受预设的八个合成文件名，核对进程、所属窗口和标题「选择 TXT 或 Markdown 稿件」。只有系统选择器接收合成文件路径。

1. 打开「文件 → 导入文稿」，填入待保留的粘贴文本。取消选择，再逐一选择截断的 UTF-16、含空字符的 Markdown、超出 8 MiB 一字节的 TXT 和 CSV。检查取消不报错，每次拒绝均给出对应说明，原输入和项目保持不变。
2. 依次核对 UTF-8 的「初稿.txt」、UTF-8 BOM 的「雪夜.TXT」、UTF-16 BE 的「春分.markdown」和 UTF-16 LE 的「退潮之前.md」。核对默认作品名称、编码和文件字节数，检查 TXT 自动按中文章名、Markdown 自动按标题分成两章。分别核对每章和「查看原稿」中的全文，前三份均放弃导入。
3. 在最后一份点「导入为新作品」。确认前从 SQLite 独立核对原有作品、正文、版本和命令回执均未改变。确认后打开「河堤上的信箱」，关窗退出，重启后用项目选择器重新打开。在界面核对首章，在 SQLite 逐字核对两章的标题行、空白、CRLF、LF 和单独的 CR。原作品和八个源文件应保持不变。
4. 重开后勾选「原样拼接正文」，通过实际目录选择器导出到本次隔离演练的空「副本」目录。核对 `退潮之前合稿.txt` 与合成稿按原章序拼成的 UTF-8 字节完全相同。原件是带签名的 UTF-16 LE 文件，比较对象是解码后的正文。
5. 关闭导出窗口，再次用同样的文件名和「原样拼接正文」预览，选择同一目录。整部作品共 135 字节，应与同名文件一致。改选「当前章节」后，首章的 70 字节与文件开头相同，文件还有后续内容。点「定位首处差异」，在交稿核对中检查第 71 字节、第 4 行第 1 列。标记应在首章末尾，不增加正文字符。
6. 点「返回设置」后改选「整部作品」，应再次显示内容一致，差异定位入口消失。再选「当前章节」，点「定位首处差异」和「回正文修改」。导出窗口关闭，焦点应回到首章正文，光标位于最后一个换行之后。编辑器把 CRLF 显示为一个换行，光标从 0 算起位于 26。正文保持原样。
7. 点「继续核对 TXT」，核对文件名仍为 `退潮之前合稿.txt`，已勾选「原样拼接正文」，预览仍为首章的 70 字节。目录须重新选择，替换框和差异定位入口均消失，「开始导出」不可用。直接关闭窗口，检查原文件的内容、身份及修改时间未变，目录内没有额外文件。整个核对过程不勾选替换，不发起第二次导出。
8. 终端应报告两次正常退出。检查证据目录中的 `results.json`，`complete` 和 `manuscriptPicker.reopened` 均为 `true`，`importReceipts` 为 1，`chapters` 为 2，`files` 包含八组文件名、字节数和 SHA-256。目录只用于本次演练，勿提交到仓库。

核对 `manuscriptPicker.verbatim` 下的记录。

| 字段 | 预期 |
| --- | --- |
| `bytes` | 135 |
| `sha256` | `ebb8220179caef96802b59274ae66245123418de847c843001e427ef35d6e675` |
| `comparedWithoutReplacement`、`resumedWithoutFolder` | 均为 `true` |
| `firstDifference.kind` | `existingLonger` |
| `firstDifference.byte`、`firstDifference.line`、`firstDifference.column` | 71、4、1，均从 1 开始计数 |
| `editorCaret` | 26 |

Linux 上的解码测试和 Chromium 合成选稿可单独验证数据与界面。实际的 Windows 所属窗口、系统对话框、文件共享限制和进程退出需要在上述环境中验证。
