# vss Windows 作品导出开发版

P0-06-EXPORT · Windows x64 · Development

双击 `vss-desktop-dev.exe`，选择「新建项目」，再选择本机 NTFS 固定磁盘上的一个可写空文件夹。创建项目和第一部作品后可以直接写正文。所选文件夹本身就是项目目录。

## 导出整部作品

在写作区按 Ctrl+Shift+E，选择整部作品、当前章、连续范围或自选章序。支持 UTF-8 TXT、Markdown、DOCX、HTML、EPUB 及 PDF。导出前先完成保存，回收站章排除在外。可按章生成独立文件，重名时先核对再确认。正文临时副本仍用 Ctrl+Shift+S。

详见 [导出选项、格式保真、替换保护与回退](EXPORT.md)。

## 留稿与恢复

写完一段按 `Ctrl+Alt+S` 创建命名版本。继续改稿后点顶部「版本历史」或按 `Ctrl+H`，选择历史稿，在「对比目标」选择当前正文或另一个历史稿。对照时按 `F7` / `Shift+F7` 定位差异。核对作品和章节，点「恢复此版」并确认。恢复前的稿子可以在「恢复记录」里找回。

「已标星」便于管理重要的命名版本。标星和取消星标都不会修改快照。编辑框的 `Ctrl+Z` / `Ctrl+Y` 处理即时输入。上一次章节整理可以在后续正文写入前用 `Ctrl+Alt+Z` 确认撤销或重做。

若上次意外结束且存在已写入的恢复草稿，重开原项目会先显示对照。可以恢复、另存 TXT 后继续磁盘稿、保留磁盘稿或稍后再决定。见 [完整使用说明、恢复边界与数据设计](VERSION_HISTORY.md)。

## 管理章节

**从首批写作版升级时，先另存重要正文。** 原目录打开后，未分章的正文显示为「第一章」。只打开或直接续写不会创建分节。首次确认改名、新建或拆分章节后，整个项目就需要用章节版打开。具体规则和故障回退见 [章节存储说明](CHAPTERS.md)。

- 在左侧「作品目录」选「章节」。点「新建章节」或按 `Ctrl+Shift+N`，在当前章之后插入一章。新章名可改，允许同名。
- 按 `F2` 重命名当前章。拖动章行排序，或在章行获得焦点后按 `Alt+↑/↓`。移动不改写章名。点搜索按钮按标题筛选。
- 将光标放在正文中间，按 `Ctrl+Shift+Enter` 拆分。光标前的文字留在原章，后半部分移入新章。用章行菜单「合并到上一章」时两段直接相接，需要空行时请先自行留出。
- 「移入回收站」保留正文和位置，至少留下一个活跃章节。合并后的源章也会进入回收站。恢复该章不会撤销已经合并的文字。
- 按 `Alt+PageUp` 或 `Alt+PageDown` 切章。左右拆分正文区域可对照阅读其他章节。每部作品分别记住最近打开的章节。

## 写作与重开

- 停笔后自动保存。右下角显示「已保存」时，本次修改已经写进项目。按 `Ctrl+S` 可立即保存。
- 正常关闭窗口会等待最后一次写入。若中文输入法仍在组词，先完成选字，再关闭窗口。
- 重新启动后，选择「打开项目」并选中原目录，或从「本机项目」进入。切换作品前先保存当前正文。按 `Ctrl+N` 可新建另一部作品。
- 切章前会等待当前章保存成功。若写入失败，窗口保留草稿。编辑时按 `Ctrl+Shift+S`，关窗遇阻时点「另存副本」，选择另一个本机 NTFS 固定磁盘上的可写目录保存**当前章**的 UTF-8 TXT。解除占用或解决磁盘问题后再重试。另存副本不会将项目标记为已保存。

## 数据保全

项目目录内的 `project.vss-dev.json`、`data/project.sqlite3`、迁移锁、备份及可能出现的日志应作为一个整体保留。本机登记位于 `%LOCALAPPDATA%\com.visualstorystudio.desktop.development\writer-v1\bindings`。请保持 Windows 账户、项目原路径、目录及数据库身份不变。项目列表最多显示 20 条登记，较早的项目可按原目录打开。

建库备份只含迁移前的初始项目，无法找回后续稿件。试用请用非正式材料，重要段落另存 TXT。若读取失败，保留完整目录和登记，切勿删除日志、用空文件替换数据库或重新初始化。草稿恢复依赖成功落盘的检查点，不能保证找回仍在输入法、进程内存或未完成事务中的内容。当前不提供跨机迁移、损坏数据库自动修复或正式项目导入。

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

三条章节窗口命令分别检查章节结构与重开、写锁及重试、拖动与键盘排序及跨作品切换。另可用 `node tests/writing-smoke.mjs $exe $env:TEMP --chapter-legacy $oldExe` 检查跨版行为。`$oldExe` 是已留存的首批写作版原文件，测试前校验其 SHA-256。测试使用独立 UUID 的合成项目，旧版和新版均须保持可用。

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

窗口脚本使用真实 EXE、系统目录对话框与隔离 WebView2。输入事件来自 CDP，显示缩放还包含 WebView2 模拟值。测试不会读写系统剪贴板，不能替代实体中文输入法候选窗、真实剪贴板粘贴或多显示器切换测试。负载用例显式运行并保留合成夹具，可把 `VSS_HISTORY_SCALE_OUTPUT` 设为本机已有的空测试目录。不要指向创作项目。

窗口测试以随机 UUID 隔离本机登记和 WebView2。EXE 参数后的路径指定一个已有的证据父目录。脚本在其下新建独立合成目录，只操作指定进程的系统对话框，打印证据位置并写入 `results.json`。记录退出码、已验证的内容哈希、截图与 `complete`。默认覆盖目录选择、自动保存、关窗、写锁与副本。加 `--editing` 验证组词事件、长文本、两部作品和读取失败，最后会故意损坏本次合成库的一条记录。请勿把测试目录当作创作项目。
