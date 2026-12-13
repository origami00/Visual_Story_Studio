# Windows x64 Development 便携交付

本工具构建与验证 `com.visualstorystudio.desktop.development` 的无签名便携 ZIP。程序包只包含 `vss-desktop-dev.exe`、`manifest.json` 与 `README.txt`。Tauri 保持便携构建配置。MSI、NSIS、注册表与正式安装的准入条件仍由 P0-03 安装提案管理。 [Windows 安装准入提案](../../docs/development/P0-03-WINDOWS-INSTALL-ADMISSION-PROPOSAL.md)

## 从同一提交构建和校验

从仓库根目录运行。使用 Windows x64、仓库锁定的 Node 22.19.0 和 pnpm 11.7.0，以及 Rust 1.100.0、Windows SDK、MSVC 编译工具。交互验收还需要已可用的 WebView2 Runtime。

```powershell
$source = git rev-parse HEAD
python -B apps/desktop/tools/windows-portable.py build --commit $source --out C:\vss-candidates\vss-development.zip
python -B apps/desktop/tools/windows-portable.py verify C:\vss-candidates\vss-development.zip --commit $source --sha256 $expectedArchiveSha256
```

`build` 使用临时 Cargo 输出目录，构建并归档同一份发布程序。输入缓存齐备时可加 `--offline`。记录命令输出中的 `archiveSha256`、完整源提交、程序 SHA-256 和迁移谱系。独立复验时从构建证据获取 `$expectedArchiveSha256`，并在正式交付之外保留这些信息。对于已经由同一构建规程标记的程序，可使用 `pack --exe <候选程序> --commit <完整源提交> --out <ZIP>` 重新归档。

验证器检查 Windows x64 GUI PE、Development 标识、Windows 版本资源、嵌入的源提交和迁移谱系、ZIP 成员及各文件摘要。给定同一程序和清单，归档顺序和时间戳固定。静态验证结果与 Windows 运行证据分别记录。

## 暂存、失败查验与程序回退

在本机固定 NTFS 盘上使用专用的空程序目录和独立的合成项目。目录标记固定了 Development 及便携格式。工具只读写程序目录，旧程序和原始 ZIP 保留在按摘要命名的发布子目录。

```powershell
$portableRoot = 'C:\vss-candidates\portable-exercise'
New-Item -ItemType Directory $portableRoot
python -B apps/desktop/tools/windows-portable.py init $portableRoot
python -B apps/desktop/tools/windows-portable.py stage $portableRoot C:\vss-candidates\vss-development.zip --sha256 $expectedArchiveSha256
python -B apps/desktop/tools/windows-portable.py activate $portableRoot $expectedArchiveSha256
python -B apps/desktop/tools/windows-portable.py current $portableRoot
```

`stage` 核验归档，再在独立目录写入并重读。显式 `activate` 重新核验后原子切换 `current.json`，继续跟踪上一程序目录。当前程序副本损坏时，回退会用保留的原始 ZIP 核实其谱系。若复制、校验或指针替换失败，运行 `current` 读取实际状态。保留原有目录和失败记录。没有有效活动指针时，重新选择已经核验的程序副本。

`rollback <程序目录>` 只切换到已验证的同谱系前一程序。若谱系已变化，保持当前程序登记并使用项目的备份和维护流程核对数据兼容性。项目升级前备份由应用的明确确认流程产生。便携指针切换不启动程序，也不迁移或恢复项目数据库。

## Windows 测试证据

- 在交互式 Windows 桌面上，用 `current` 输出的实际程序路径运行 `apps/desktop/tests/writing-smoke.mjs <候选 EXE> <证据父目录> --core`。验收输出的程序 SHA-256 应与 ZIP 清单一致。另可通过 `tests/windows-candidate.mjs --desktop` 执行现有合成场景，请分别保留其编译和运行摘要。
- 合成旧版升级使用固定 SHA 的 004 开发候选。现有 `tests/writing-smoke.mjs <新 EXE> <证据父目录> --upgrade-work <旧 EXE>` 验证暂不升级、明确备份升级、原稿和已登记身份保留。独立存放两份程序。
- 可在任意系统运行 `python -B apps/desktop/tools/test_windows_portable.py -v`，覆盖 PE 资源、确定性归档、校验拒绝、指针写入失败、同谱系程序回退与跨谱系拒绝。此项属于静态程序和文件操作测试，Windows 运行结果另行取得。
