# vss Windows 创作工作区开发版

P0-06 · Windows x64 · Development

完整解压试用包，双击 `Visual Story Studio.exe`（本地编译的文件名为 `vss-desktop-dev.exe`）。在「新建项目」中选择本机 NTFS 固定磁盘上的一个可写空文件夹。创建项目和第一部作品后可以直接写正文。所选文件夹本身就是项目目录。试用请用新建的合成稿件，保留正式资料及备份。

## 打开工作区

- 「文稿」中新建或打开同一作品下的剧本。「正文变体」按故事节点管理，自有稿与引用稿分开。修改引用稿前先确认复制，重开时按提示处理待恢复草稿。
- 「故事」中建立模板、父节点和子节点，可将节点与章节关联。人物、设定、事件、世界和时间线共用当前项目。先新建人物和事件，再到「人物状态与弧光」记录变化。在「故事曲线与分析」新建指标与系列后，为直接子节点评分。未评分的节点保留为空。
- 「视觉」→「视觉资产」导入图片，查看版本与作品引用。在「图片地图」中选定图片版本，再画点、路线或区域。导入后续版本不会更换既有地图底图。换图需预览校准并明确确认。
- 素材登记中断时，先在原对话框点「核对并重试」。已重启则在项目相册点「找回未登记素材」，核对大小及摘要，选择副本并确认独立登记或追加版本。来源不明、未通过核验或旧版随机文件名的文件应完整保留。备份遇未登记文件会停止，切勿据此直接删除文件。

## 在开发版里试用

### 导入已有稿件

1. 打开项目，点「文件 → 导入文稿」或总览里的「导入文稿」。新建作品时也能点「从文稿导入」。可直接粘贴正文，或从本机选择一个 `.txt`、`.md`、`.markdown` 文件。开发版试用请用合成稿。
2. 核对作品名和目录。纯文本默认按中文章名分章，Markdown 默认按行首的井号标题分章，可限定标题级别。也可以选「整篇一章」。点章名查看正文，用「并回正文」修正误识别。改章名只改目录。要从正文删去标题行，请取消「在正文保留标题行」，确认没有误删。
3. 点「导入为新作品」，核对章数，再点「确认导入」。原作品和源文件保留。首次修改一章后，可在「版本历史」查看这章的「导入初稿」。如果出现「重试原导入」，请在原窗口重试，或先复制原稿，再重开项目核对总览。

支持 UTF-8 和带 BOM 的 UTF-16。文件与解码后的 UTF-8 正文均不超过 8 MiB，每次最多 2,000 章。详见[导入、核对与恢复](MANUSCRIPT_IMPORT.md)及[Windows 合成稿演练](tests/manuscript-picker.md)。

### 一次选稿，逐处校订

1. 在写作区点「文件 → 对照外部稿」。核对章节顺序，选择 TXT 或 Markdown 文件。按照所选章序拼接正文，保留原有空格和换行，不额外添加章名。
2. 想连续核对同一稿，勾选「继续对照时沿用此稿」。默认每次重新选稿。想留下自己的写法，在能采纳的差异旁点「保留原文」，正文不变，自动前往下一处待核对的差异。
3. 在「待核对」和「已保留」之间切换，用 `F7` 和 `Shift+F7` 翻看当前列表。想改主意，找到已保留的那一处，点「恢复待核对」。看到「已核对全部差异」时，保留处仍与外部稿不同。只有两边文字、空格和换行都相同时才会显示「正文一致」。
4. 要采用外部稿，点「采纳此处」预览。也可以点「自行改写」，输入自己的版本，再点「预览改写」。确认后只修改标记处并自动保存。继续输入或自行换章前，可用 `Ctrl+Z` 撤销、`Ctrl+Y` 重做最近一次采纳或改写。
5. 点写作区底栏的「继续对照」。保存成功后按原章序重算，从上次所在的外部稿位置接着看，后面没有待核对项时回到开头。先前保留的差异若变了文字、换了章节或并入另一段，会重新出现，方便复核。
6. 副本和标记只留在本次对照的内存中。外部文件有更新时点「重新选择」，换稿后需重新勾选。取消勾选或改变对照范围会清除标记。点底栏「继续对照」旁的 ×「结束对照」、关闭对照窗口或自行换章都会清除副本和标记，已改正文保留。

#### 在长稿中找一句话

打开「差异目录」，输入标记处的原文、外部稿文字、章名或 `#173`。也可用全角 `＃１７３`。编号按整次对照排序，包含已保留的差异，筛选不会重新编号。目录显示作品中的章序和章内行号。唯一命中时可以先看两边的前后文。点行定位，或用上下键、`Page Up`、`Page Down` 和 `Enter`。按 `Ctrl+F` 回到查找框，按 `Esc` 退出目录。

要逐章核对，先选「章节」，再选「类型」。例如选「第 3 章 · 回程」和「替换」，点「待核对」，再输入「按响喇叭」。顶部数字按章节和类型统计，底部显示查找结果数。清空查找框只去掉关键词，「清除筛选」恢复整个目录。同一次对照中，重进目录会记住章节和类型，清空查找框并显示全部状态。勾选沿用此稿后继续对照也会保留这两项。重新选定文件后重置。

筛选只影响目录。`F7` 和 `Shift+F7` 仍在对照窗口的整个当前列表中切换。只涉及标点或空白的差异也可按插入、删除或替换查找。跨章差异按起点归章，章界插入按后面第一个有正文的章节列出，稿末则归入最后一章。「合并段」尚未分类，需展开后才能按类型查找。

首次最多列 100 处。若最后一处显示「合并段」，其中的文字尚未逐处列出，不能直接采纳、改写或保留。点「展开后续」可依次查看最多 300、1,000、3,000、10,000 处。目录内也能展开，查找条件不变。点「取消展开」或按 `Esc` 会回到上次结果。勾选沿用此稿后，继续对照会按先前展开的范围重算，编号可能变化。达到上限时可另选部分章节与对应的外部稿核对。

#### 在标记处写第三种说法

例如原文是「按响喇叭」，校订稿改成「抬手招呼」。点「自行改写」，输入「让车灯眨了两下」。用「用原文」或「用外部稿」可重置输入框。`Enter` 用于换行。预览后点「返回修改」可以接着写，点「取消」放弃本次改写。确认后若与外部稿仍有差异，继续对照时会再看到这处，可检查后点「保留原文」。

自行改写仅在可安全采纳的位置提供。输入必须与原文不同，非空，最长 144 个 UTF-16 代码单元（例如 CRLF 和 𠮷 各占两个单位）。改写后的所选正文仍须不超过 8 MiB。遇到跨章、组合字符边界不明确、长段或需要清空标记文字时，可回正文手动修改。

### 从通读到交稿

1. 在正文上方点「阅读作品」。选中同一章内的一句话，点「回正文修改」，或在阅读区按 `Ctrl+Enter`。主编辑器会选中对应原文。没有选区时会定位到可见正文行。只想保留原来的写作光标，点「返回写作」。同一作品的不同文稿分别记录阅读进度。
2. 在「文稿」点「文稿校对」，也可以按 `F3` 搜索这个命令。它会先保存，再在本机检查当前文稿。按章或类别筛选，用 ↑、↓、Home、End 和翻页键浏览疑点。选中列表里的疑点按 Enter 回正文。发现相邻重复段时可点「查看前一处」核对出处。
3. 校对只标出疑点。改稿后点底栏的「继续校对」会重新检查。想保留一句台词里的特殊标点，可「略过此处」。改动正文、切换文稿或结束校对后，略过记录会清除。若提示只显示部分结果，请缩小范围复查。
4. 想先留意见，选中可批注的疑点，点「写修改建议」。核对摘录、改写建议，点「保存批注」才会写入。在「书签与批注」选「未处理」，逐条「定位原文」或「标为解决」。进度按当前筛选范围计算。详见[逐条校阅](ANNOTATIONS.md)。
5. 按 `Ctrl+Shift+E` 打开「导出作品」。选择要交付的章节，点「交稿核对」。可按交稿顺序查看章首、章末、同名章及空章。核对时尚未生成文件。确认无误后再选目标目录并导出。详见[逐章核对](EXPORT.md#逐章核对)。

### 回到停笔处

- 在正文按 `Ctrl+G`，或点「章节」→「转到行列」。输入 `3:3` 或 `３：３`，核对预览，按 Enter 跳到第三行第三列。只写行号会到行首。空行计入行号，自动折行不计。遇到重音字母或组合表情内部的位置，按提示改用前后可停靠的列。分屏时先点要定位的正文。按 Esc 取消，原选区保留。
- 保存成功并正常关闭项目后，在本机重开同一篇正文，光标会回到选区的活动端。直接续写不会覆盖上次选中的字。调整窗口或字号后，页面会尽量显示原先读到的位置。
- 「编辑器」里的「重开项目时回到停笔处」按项目设置。取消勾选会清除本机记录的位置。该记录只含标识、版本、位置与排版参数，不含正文、标题或路径。遇到待恢复草稿，先核对草稿。版本变化或位置无效时不套用旧位置。

### 只替换选中的几处

在「视图」打开「跨章节查找与替换」，填入原词与新词，点「查找并预览」。例如三章中有五处“旧灯塔”，只勾选三处旁白，保留台词和地址。初始没有勾选，翻页保留选择。点「替换所选命中…」核对将改几章几处、保留几处，再勾选声明并确认。要改完整章节，可勾选章名。**替换框留空会删除所选文字。** 完成后再查原词，每个改动章节均可在版本历史中查看替换前的保护版本。

### 从搜索回到写作区

- 在「视图」打开「项目搜索与引用」。搜一句重复台词，根据剧本段号区分结果，再点「打开准确命中」。也可搜场景目标、冲突、结果、线索、事件的单个叙事功能，以及时间模型的中文名或标识。若原稿已更新，请重新搜索。
- 在查找框按 Enter 搜索，按 ↓ 进入结果列表。用 ↑、↓ 或 Home、End 选择本页结果，按 Enter 查看详情，再按 Enter 打开。也可按 Tab 选择「返回结果」，或按 Esc 关闭搜索。
- 打开一条结果后，在「视图」点「继续上次搜索」，或按 F3 输入这个命令。应用会用原查询和筛选条件重新搜索，找到同一条结果后选中它。目标变化时请重新选择。若原筛选对象已归档，可点「清除上次搜索」后重新查找。关闭项目或重启后会清空本窗口的搜索记录。
- 想接着写原稿，点「视图」里的「返回搜索前文档」。从正文出发时会尽量恢复选区和滚动位置。同章跳转保留编辑框的撤销记录。原章正文变化或无法核对时回到章首，原章已归档时留在当前文稿。当前修改保存失败时可先重试，原位置会保留。
- 选择「文档」查小说文稿名，打开后在写作区顶端选中标题，保留上次阅读的章节。选择「章节」查同名章，按作品名和章号区分。选「正文变体」查稿名或正文，结果会带上故事节点。引用稿保留引用关系，打开和查找都不会复制或改写正文。
- 选择「书签与批注」查笔记内容、书签名或原文摘录。打开后点「定位原文」可回到当时标记的位置。原文被替换时仍可查看旧摘录，回到正文选择新位置后才能重新关联。关闭面板后，用「视图」里的「返回搜索前文档」回到原章。

### 对照版本与制作分镜

- 在「正文变体」打开「派生谱系与对照」，选中祖先后点「定位精确派生来源」。左栏显示派生当时的正文，右栏显示当前已保存稿。旧记录可能缺少证据，详见[可核验范围](src/variants/VARIANT_ORIGINS.md)。
- 写作统计按保存记录核对新增和删除的字数。拆章、合并、还原、批量辅助修改及其撤销不计作手写。回收站中的原有写作记录仍可核验。历史缺失或损坏时无法给出可信总数。
- 在保全记录中选择恢复出的独立副本。选定章节、剧本元素或变体后，左栏选历史检查点，右栏选另一检查点或保全时的当前稿，点「核验并对照」。对照只读。两侧合计超过 4 MiB 时仍可逐页查看单稿。
- 在「视觉」的「镜头管理」中点「批量从分镜建镜」。已关联卡片默认跳过。核对选择后，按故事板顺序一次追加镜头草稿，再填写时长和字幕。保存遇到来源变化时，读取最新故事板后重新选择。
- 在图册展开「道路路径与连通性」，分别选起终点道路和顶点。相同坐标的顶点才相连。路径长度按固定底图的像素计算，断路可以定位两端。换底图后请重新核对图册。

## 导出整部作品

在写作区按 Ctrl+Shift+E，选择整部作品、当前章、连续范围或自选章序。支持 UTF-8 TXT、Markdown、DOCX、HTML、EPUB 及 PDF。导出前先完成保存，回收站章排除在外。可按章生成独立文件，重名时先核对再确认。正文临时副本仍用 Ctrl+Shift+S。

详见 [导出选项、格式保真、替换保护与回退](EXPORT.md)。

## 留稿与恢复

写完一段按 `Ctrl+Alt+S` 创建命名版本。继续改稿后点顶部「版本历史」或按 `Ctrl+H`，选择历史稿，在「对比目标」选择当前正文或另一个历史稿。对照时按 `F7` / `Shift+F7` 定位差异。核对作品和章节，点「恢复此版」并确认。恢复前的稿子可以在「恢复记录」里找回。

「已标星」便于管理重要的命名版本。标星和取消星标都不会修改快照。编辑框的 `Ctrl+Z` / `Ctrl+Y` 处理即时输入。上一次章节整理可以在后续正文写入前用 `Ctrl+Alt+Z` 确认撤销或重做。

若上次意外结束且存在已写入的正文草稿，重开原项目会先显示对照。多份草稿可从目录任选一份。用「仅备份 TXT」可保留这份待处理草稿。「另存 TXT 并移除草稿」会在另存成功后移除这份草稿，继续使用磁盘稿。恢复前，先看同一文稿另有几份草稿会失去直接恢复资格。需要的稿件可先逐份备份。选稍后处理可返回项目库。见[草稿处理](DOCUMENT_PERSISTENCE.md)与[版本历史](VERSION_HISTORY.md)。

需要核对整个项目时，打开「文件」→「项目备份与恢复」。按 `Ctrl+F` 搜索路径、日期或备份 ID，可按状态与数据版本筛选。还原前请核对来源、目标和校验结果。副本放在独立位置，原稿保持原样。见[浏览与还原备份](BACKUP_BROWSE.md)。

## 管理章节

**从首批写作版升级时，先另存重要正文。** 原目录打开后，未分章的正文显示为「第一章」。只打开或直接续写不会创建分节。首次确认改名、新建或拆分章节后，整个项目就需要用章节版打开。具体规则和故障回退见 [章节存储说明](CHAPTERS.md)。

- 在左侧「作品目录」选「章节」。点「新建章节」或按 `Ctrl+Shift+N`，在当前章之后插入一章。新章名可改，允许同名。
- 按 `F2` 重命名当前章。拖动章行排序，或在章行获得焦点后按 `Alt+↑/↓`。移动不改写章名。点搜索按钮按标题筛选。
- 将光标放在正文中间，按 `Ctrl+Shift+Enter` 拆分。光标前的文字留在原章，后半部分移入新章。用章行菜单「合并到上一章」时两段直接相接，需要空行时请先自行留出。
- 「移入回收站」保留正文和位置，至少留下一个活跃章节。合并后的源章也会进入回收站。恢复该章不会撤销已经合并的文字。
- 按 `Alt+PageUp` 或 `Alt+PageDown` 切章。左右拆分正文区域可对照阅读其他章节。每部作品分别记住最近打开的章节。

## 写作与重开

- 停笔后自动保存。右下角显示「已保存」时，本次修改已经写进项目。按 `Ctrl+S` 可立即保存。
- 「草稿已暂存」表示有可恢复的副本。若正文保存失败，解除磁盘占用后点「重试」或按 `Ctrl+S`。关窗受阻时，点「继续编辑」可留在当前稿件。详见[保存失败与恢复](DOCUMENT_PERSISTENCE.md#小说正文保存失败后继续写作)。
- 正常关闭窗口会等待最后一次写入。若中文输入法仍在组词，先完成选字，再关闭窗口。
- 重新启动后，选择「打开项目」并选中原目录，或从「本机项目」进入。切换作品前先保存当前正文。按 `Ctrl+N` 可新建另一部作品。
- 切章前会等待当前章保存成功。若写入失败，窗口保留草稿。编辑时按 `Ctrl+Shift+S`，关窗遇阻时点「另存副本」，选择另一个本机 NTFS 固定磁盘上的可写目录保存**当前章**的 UTF-8 TXT。解除占用或解决磁盘问题后再重试。另存副本不会将项目标记为已保存。

## 数据保全

项目目录内的 `project.vss-dev.json`、`data/project.sqlite3`、迁移锁、备份及可能出现的日志应作为一个整体保留。本机登记位于 `%LOCALAPPDATA%\com.visualstorystudio.desktop.development\writer-v1\bindings`。请保持 Windows 账户、项目原路径、目录及数据库身份不变。启动页最多显示 20 条登记。「本机项目中心」可搜索全部登记，并按项目 ID 保存固定、隐藏和最近打开偏好。诊断由用户主动发起，只读检查本机登记、数据库版本与目录容量。

建库备份只含迁移前的初始项目，无法找回后续稿件。试用请用非正式材料，重要段落另存 TXT。若读取失败，保留完整目录和登记，切勿删除日志、用空文件替换数据库或重新初始化。草稿恢复依赖成功落盘的检查点，不能保证找回仍在输入法、进程内存或未完成事务中的内容。当前不提供跨机迁移、损坏数据库自动修复或正式项目导入。

## 项目升级、作品归档与完整备份

- 打开已登记、版本在 004 及以上且低于当前开发谱系的项目时，先阅读升级确认中的目录和版本。确认后，应用复核本机目录、数据库身份和用户核对时的数据库指纹，保留一份已验证的迁移前数据库，再连续执行所需迁移。本构建支持的开发版本见[逐版校验清单](tests/development-lineage.json)。较早的候选程序不能打开高于其上限的数据库。
- 在「本机项目中心」点「暂不升级」后，筛选、页码和所选项目会保留。升级失败时，回到该项目可查看本次窗口内的提示并复制备份路径。请区分最后确认的版本与迁移前备份的版本，重新诊断后再决定是否继续。
- 从「总览」搜索作品名称或简介，编辑作品信息，或归档作品。归档保留正文、章节和历史，可从「已归档」恢复。若作品有待处理的恢复草稿，需要先核对草稿。
- 从「项目备份与恢复」选择原项目外的本机 NTFS 目录。手动或定时备份生成独立的完整副本，包含数据库、项目文件、已有迁移前备份和核验清单。定时任务仅在应用运行且相应项目打开时执行。
- 「还原到独立位置」在新目录保留通过校验的项目文件及清单，并保持原项目、原备份与本机登记。恢复出的副本可离线检查。应用依靠原路径和 NTFS 文件身份打开项目，因此不会自动登记恢复副本。旧备份清单记录先点「校验」再还原。
- 升级中断后保留整个项目、日志、已公布备份和未完成目录。每个版本分别提交。重试时须重新确认当前已提交的版本，应用先独立备份该版本再继续。若存在日志或原身份变化，应用停止升级；不要删除日志、替换原数据库或在未完成的备份目录内再次运行恢复。

## 在 Windows 上检查开发试用包

可下载 [独立窗口检查](tools/release-smoke.ps1)。把脚本和原 ZIP 放在同一目录，从本轮交付记录取得完整源码提交与 ZIP 的 SHA-256。在 Windows x64 交互桌面上运行下列命令，替换三个占位值。检查使用单独的测试登记，打开空项目中心，取消新建表单后退出。它不会创建项目。实际写入、重开和输入法仍需用合成项目验证。

```powershell
powershell.exe -NoProfile -NonInteractive -STA -File .\release-smoke.ps1 -ZipPath '.\<试用包文件名>.zip' -Sha256 '<64 位 ZIP 摘要>' -DevelopmentSource '<40 位源码提交>'
```

脚本只接受与指定提交相符的开发包目录和完整来源行。GNU 试用包保留同目录的 WebView2Loader.dll。若使用另行验证的 MSVC 四文件试用包，需加 `-Msvc`。退出码为 0 且结果为 `development-smoke.v1`、`complete: true`、`stage: PASSED` 时，说明窗口检查通过。正式 0.1.0 使用[独立入口](tools/release-smoke-0.1.0.md)。

## 本地构建和检查

在本目录打开 PowerShell。依赖版本和原 Runner 的复用方式见 [兼容性记录](COMPATIBILITY.md)。试用只需 Windows x64 及 WebView2。构建使用 Node 22、pnpm 11.7.0、Rust MSVC 1.100.0、Visual Studio C++ 工具及 Windows SDK。窗口测试另需有桌面的 Windows 会话、Windows PowerShell 5.1 和可运行 `python` 的 Python 3。

```powershell
. ..\..\scripts\toolchain\Initialize-VssToolchain.ps1 | Out-Null
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-msvc'
$env:PATH = "$env:USERPROFILE\.rustup\toolchains\$env:RUSTUP_TOOLCHAIN\bin;$env:PATH"
$env:CARGO_TARGET_DIR = Join-Path $PWD 'src-tauri\target'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_PROFILE_DEV_INCREMENTAL = 'false'
pnpm.cmd install --frozen-lockfile
pnpm.cmd typecheck
pnpm.cmd test
pnpm.cmd build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --target x86_64-pc-windows-msvc --all-targets --no-deps -j 2 -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked --target x86_64-pc-windows-msvc -j 2
cargo build --manifest-path src-tauri/Cargo.toml --locked --target x86_64-pc-windows-msvc -j 2
$exe = Join-Path $env:CARGO_TARGET_DIR 'x86_64-pc-windows-msvc\debug\vss-desktop-dev.exe'
node tests/writing-smoke.mjs $exe $env:TEMP --chapters
node tests/writing-smoke.mjs $exe $env:TEMP --chapter-failure
node tests/writing-smoke.mjs $exe $env:TEMP --chapter-layout
```

已缓存依赖时可以给安装和 Cargo 构建、检查、测试命令加 `--offline`。前端变更后先重新构建 `dist`，再编译桌面程序。每条命令应成功后再执行下一条。

使用 `runStudio` 的浏览器场景默认从源码加载前端。要检查打包后的分块和按需加载，请先执行 `pnpm build`，再在单独的 PowerShell 会话中运行下列命令。缺少 `dist/index.html` 时测试会停止。该模式仍使用 Chromium、测试专用通信和隔离的 Rust/SQLite 合成项目，Windows 交互桌面检查单独执行。

```powershell
$env:VSS_STUDIO_DIST = '1'
node tests/studio-save-retry.mjs
node tests/studio-save-contention.mjs
node tests/studio-editorial-trial.mjs
node tests/studio-search-panel.mjs
node tests/studio-search-resume.mjs
node tests/studio-search-resume-ime.mjs
node tests/studio-search-return.mjs
node tests/project-center-flow.mjs
node tests/studio-search-chapters.mjs
node tests/studio-search-annotations.mjs
node tests/studio-search-variants.mjs
```

`studio-save-contention.mjs` 另需 Python 3（Windows 上的 `python` 或 Linux 上的 `python3`）。它只对本次临时合成项目持有 SQLite 写锁，独立读回关窗受阻时的旧稿、解除占用后的恢复草稿，以及重试和两次重开后的正文。这里模拟的是窗口关闭事件。

三条章节窗口命令分别检查章节结构与重开、写锁及重试、拖动与键盘排序及跨作品切换。另可用 `node tests/writing-smoke.mjs $exe $env:TEMP --chapter-legacy $oldExe` 检查跨版行为。`$oldExe` 是已留存的首批写作版原文件，测试前校验其 SHA-256。测试使用独立 UUID 的合成项目，旧版和新版均须保持可用。

### 连续对照的合成稿检查

运行 `node tests/file-rewrite.mjs`、`node tests/file-rewrite-guards.mjs` 和 `node tests/file-rewrite-lines.mjs`，检查自拟措辞、取消、撤销重做、重复按键、混合换行、保存失败和并发改动。运行 `node tests/file-compare-expand.mjs`、`node tests/file-compare-directory.mjs` 和 `node tests/file-compare-filters.mjs`，核对超过 300 处后的定位、取消展开、同名章与类型筛选、翻页和再次对照。

在本目录运行 `node tests/file-compare-session.mjs`、`node tests/file-compare-position.mjs` 和 `node tests/file-compare-session-guards.mjs`，验证同名章反序改稿与撤销、变长编辑后的定位、保存失败与重选稿件。另运行 `node tests/file-compare-keep.mjs` 和 `node tests/file-compare-keep-guards.mjs`，检查保留、逐处恢复、改稿后重算与标记清除。使用 Chromium 和临时 SQLite 项目，系统选稿器由合成输入代替。Windows 原生窗口另按[合成稿演练](tests/manuscript-picker.md)检查。

### 从通读到交稿的三章验收

`studio-editorial-trial.mjs` 使用 Chromium、Rust 服务和一个临时 SQLite 项目。需安装 Python 3，Windows 使用 `python`，Linux 使用 `python3`。脚本通过界面录入《远山》三章，改写第二章、关窗重开、批注跨章重复句、解决批注、改标点和末句，再次关窗重开。九次独立只读核对包括批注草稿尚未提交、批注与锚点更新，以及两个同名章按第 1、3、2 章排列后的交稿预览。此场景模拟关窗，停在预览，不选择输出目录。可把 `VSS_EDITORIAL_EVIDENCE_DIR` 设为尚不存在的证据子目录，保存 13 张界面截图和 `trial.json`。

在 Windows x64 交互桌面使用上文编译的 `$exe`（`vss-desktop-dev.exe`），选用独立测试账户、WebView2、Python 3 和本机固定 NTFS 磁盘。下面的命令在临时目录中创建全新的测试目录。请勿传入创作项目或同步盘路径。试用 ZIP 的启动检查见[独立窗口检查](#在-windows-上检查开发试用包)。

```powershell
node tests/writing-smoke.mjs $exe $env:TEMP --editorial
```

本机脚本用系统目录对话框建稿，提前准备关窗信号，两次在输入后立即发出 `WM_CLOSE`，等进程退出再检查磁盘。第二次重开后将三个 TXT 文件写进本次测试目录下的「副本」文件夹。对比每份文件与核对页、原文和写入回执，再退出并检查项目。预期 3 次正常退出，`results.json` 中 `complete` 为 `true`，`editorial.delivery.files` 的原章序为 1、3、2，UTF-8 字节数为 203、200、164，合计 567。第二个文件含钥匙结尾，第三个含「返程票」。原稿章序保持不变。中文输入法候选词提交和实体键盘操作仍需手测。

### 第五批 Windows 验证

迁移前后可先用以下两条命令核对合成数据库。第一条检查升级预检和中断处理，第二条以每个支持的旧版为起点，单独升级到当前版、重开、拒绝旧确认，并从这次升级的备份离线还原原版。它们不会打开本机登记的作品。

```powershell
cargo test --locked --manifest-path ../../crates/migration-runner/Cargo.toml --features desktop-development-story -- desktop_development::
cargo test --locked --manifest-path ../../crates/migration-runner/Cargo.toml --features desktop-development-story -- --ignored --exact desktop_development::tests006::source_to_current_upgrade_and_offline_restore_matrix --nocapture
```

在 Windows x64 的交互式桌面会话运行以下命令。选择本机固定 NTFS 磁盘上的证据父目录。每个脚本启动独立进程和随机 UUID 的 Development 测试登记，仅使用合成项目。先按前面的步骤运行构建和原生测试，保留应用 SHA-256 及测试结果。

```powershell
$proof = $env:TEMP
$legacy004 = 'D:\VssCandidates\E\vss-desktop-dev.exe'
Get-FileHash -Algorithm SHA256 $exe, $legacy004
node tests/writing-smoke.mjs $exe $proof --upgrade-work $legacy004
node tests/writing-smoke.mjs $exe $proof --backup
```

升级用例要求已留存的候选 E（SHA-256 `039792fa824f5336b586f8f6399f4ab0902432bc1a7c3cd92d5855f195aa7711`）。它检查取消时 004 数据库和备份目录均保持原样、项目中心只读诊断、确认后出现独立可校验的 004 备份，以及升级和作品归档、恢复全过程的登记、正文、历史和收据。备份用例检查手动备份、校验失败、中止和恢复到独立位置。保留测试输出中的 `vss-writing-<UUID>` 目录、`results.json` 和截图。

另用独立合成项目验证定时任务。进入项目后将自动备份间隔设为 5 分钟，保存本机 NTFS 目标目录，保持项目打开。5 分钟到期后给调度轮询预留 30 秒，再刷新备份清单，核对新条目并校验。关闭项目，在至少一个周期后核对原目标目录，确认关闭期间无新增；重新打开后禁用定时任务并核对设置。记录起止时间、目录条目和校验结果。

运行 `node tests/project-center-flow.mjs` 可在 Chromium 或 Edge 检查真实桌面前端入口和模拟原生响应。此检查覆盖项目中心搜索、固定与隐藏、失败或取消后的记录、成功打开、作品恢复和延迟诊断。它不执行 NTFS 文件句柄或 SQLite 业务操作。

### 本批窗口与负载检查

`$chaptersExe` 指向上一批校验过的 `vss-desktop-dev.exe`。`$proof` 是已有的本机测试输出目录。请一次运行一条命令，保留完整结果目录。`--history-recovery` 会按进程句柄、可执行文件身份、父进程、随机测试标识及夹具路径验证目标，仅在独立测试程序中模拟三次异常结束。

```powershell
node tests/writing-smoke.mjs $exe $proof --history $chaptersExe
node tests/writing-smoke.mjs $exe $proof --history-structure
node tests/writing-smoke.mjs $exe $proof --history-recovery
node tests/writing-smoke.mjs $exe $proof --history-guards $chaptersExe
node tests/writing-smoke.mjs $exe $proof --history-performance
cargo test --manifest-path src-tauri/Cargo.toml --locked --offline --target x86_64-pc-windows-msvc -j 1 history_scale_native -- --ignored --nocapture --test-threads=1
```

自动验收的 `--webview` 用例只在 `--exercise=<UUID>` 和同一随机 `VSS_CATALOG_EXERCISE` 同时匹配时启动。固定的内置检查从运行中的 WebView2 控制器取得浏览器 PID，在自己的首页读取真实 DOM、打开并关闭项目中心，核验两个原生项目列表为空。独立 Win32 检查核对控制器所属浏览器、练习目录、空登记、父进程、窗口及退出码。此用例不开放调试端口。可单独执行 `--webview-cdp` 检查本机调试通道。两者都不访问真实项目。

其余窗口脚本使用真实 EXE、系统目录对话框与隔离 WebView2。输入事件来自 CDP，显示缩放还包含 WebView2 模拟值。测试不会读写系统剪贴板，不能替代实体中文输入法候选窗、真实剪贴板粘贴或多显示器切换测试。负载用例显式运行并保留合成夹具，可把 `VSS_HISTORY_SCALE_OUTPUT` 设为本机已有的空测试目录。不要指向创作项目。

窗口测试以随机 UUID 隔离本机登记和 WebView2。EXE 参数后的路径指定一个已有的证据父目录。脚本在其下新建独立合成目录，只操作指定进程的系统对话框，打印证据位置并写入 `results.json`。记录退出码、已验证的内容哈希、截图与 `complete`。默认覆盖目录选择、自动保存、关窗、写锁与副本。加 `--editing` 验证组词事件、长文本、两部作品和读取失败，最后会故意损坏本次合成库的一条记录。请勿把测试目录当作创作项目。
