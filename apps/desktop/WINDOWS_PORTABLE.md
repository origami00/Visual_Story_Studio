# Windows x64 Development 便携交付

本工具构建与验证 `com.visualstorystudio.desktop.development` 的无签名便携 ZIP。程序包只包含 `vss-desktop-dev.exe`、`manifest.json` 与 `README.txt`。Tauri 保持便携构建配置。MSI、NSIS、注册表与正式安装的准入条件仍由 P0-03 安装提案管理。 [Windows 安装准入提案](../../docs/development/P0-03-WINDOWS-INSTALL-ADMISSION-PROPOSAL.md)

## 隔离安装夹具

第 25 批增加 Development 安装夹具。从已验证的便携 ZIP 生成候选构建计划。Windows 构建使用本机预装、已经由验收方独立核对摘要的 MakeNSIS 3.13 发行工具目录。其安装器只将一个原样 ZIP 投递到持有夹具准备标记的独立临时目录。它采用当前用户权限。程序暂存、原子切换和同谱系回退沿用现有便携工具。输入 ZIP 的源码、版本、迁移谱系、文件摘要及脚本与编译器摘要记录在安装夹具回执中。

```powershell
$tool = 'apps/desktop/tools/windows-candidate-verification.py'
$candidateArgs = @('--candidate-zip', $candidateZip, '--candidate-sha256', $candidateZipSha, '--candidate-commit', $candidateCommit)
python -B $tool setup-plan @candidateArgs
python -B $tool setup-build @candidateArgs --makensis $makeNsisExe --makensis-sha256 $makeNsisExeSha --installer-dir $candidateInstallerDir
```

在可销毁的 Windows x64 NTFS 环境中，准备前一份与当前两份已独立记录摘要的安装夹具。演练核对未准备的投递被拒绝、不能通过指定目的地转向合成数据目录、重复执行保留原 ZIP。然后分别暂存并选择两份程序，尝试回退。相同谱系可回退，增加迁移谱系时回退被拒绝。合成卸载将经过完整验证的程序目录原子移至独立保留位置。过程对 SQLite 项目、素材、合成登记、待恢复日志和备份清单逐项核对内容摘要和文件身份。

```powershell
$previousArgs = @('--previous-zip', $previousZip, '--previous-sha256', $previousZipSha, '--previous-commit', $previousCommit)
python -B $tool setup-exercise @candidateArgs @previousArgs `
  --candidate-installer-dir $candidateInstallerDir --candidate-installer-sha256 $candidateInstallerSha `
  --previous-installer-dir $previousInstallerDir --previous-installer-sha256 $previousInstallerSha `
  --out $setupEvidence
```

在 Linux 可运行计划检查和合成程序生命周期单测。真实 NSIS 编译、投递和 NTFS 生命周期证据需在 Windows 运行。正式桌面安装仍需确定安装器身份、WiX 或 NSIS 渠道、签名验证、覆盖安装策略和 P0-03 首次设置凭据交接。合成夹具使用独立目录中的登记材料及 SQLite 项目。 [安装准入提案](../../docs/development/P0-03-WINDOWS-INSTALL-ADMISSION-PROPOSAL.md)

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
$plan = python -B apps/desktop/tools/windows-portable.py preflight $portableRoot $expectedArchiveSha256 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw '候选程序预检失败。' }
$plan
# 核对两个程序摘要和项目兼容版本后，再运行：
python -B apps/desktop/tools/windows-portable.py activate $portableRoot $expectedArchiveSha256 --expected-pointer-sha256 $plan.expectedPointerSha256
python -B apps/desktop/tools/windows-portable.py current $portableRoot
```

`stage` 核验归档，再在独立目录写入并重读。`preflight` 用实际激活规则核验暂存程序、当前程序、完整 SQLite 迁移谱系和版本，返回两个程序摘要、各自可打开的数据库版本，以及本次切换后是否保留同谱系程序回退。检查在程序目录内只读执行。显式 `activate` 会重新核验，使用计划中的指针摘要可阻止激活陈旧计划。激活原子切换 `current.json` 并记录上一程序目录。当前程序副本损坏时，回退用保留的原始 ZIP 核实其谱系。复制、校验或指针替换失败时，运行 `current` 读取实际状态并保留失败记录。

`rollback <程序目录>` 只切换到已验证的同谱系前一程序。若谱系已变化，保持当前程序登记并使用项目的备份和维护流程核对数据兼容性。项目升级前备份由应用的明确确认流程产生。便携指针切换不启动程序，也不迁移或恢复项目数据库。

打开工程前，在本机项目中心诊断已登记项目，核对实际 SQLite 版本和工程目录。明确升级时，应用在 `backups/pre-migration` 留存带项目、环境、源版本和数据库摘要的独立备份。升级中断时保留整个工程与日志，关闭占用进程后重新诊断，以最后确认版本重新审批。如果诊断要求 SQLite 恢复，需先按维护流程保全和处理现场。旧程序拒绝较高版本的活动数据库，离线副本与活动工程的本机登记分别核验。需要回看升级前的数据时，保留成对的备份数据库和清单，在独立位置核验保全副本。

## Windows 测试证据

- 在交互式 Windows 桌面上，用 `current` 输出的实际程序路径运行 `apps/desktop/tests/writing-smoke.mjs <候选 EXE> <证据父目录> --core`。验收输出的程序 SHA-256 应与 ZIP 清单一致。另可通过 `tests/windows-candidate.mjs --desktop` 执行现有合成场景，请分别保留其编译和运行摘要。
- 合成旧版升级使用固定 SHA 的 004 开发候选。现有 `tests/writing-smoke.mjs <新 EXE> <证据父目录> --upgrade-work <旧 EXE>` 验证暂不升级、保全未处理日志、重新审批、备份升级、原稿与已登记身份保留。随后重新启动同一个 004 程序，核验它拒绝已升级工程和跨位置的未登记离线副本，且原库、登记、描述文件、备份和清单摘要一致。独立存放两份程序。
- 可在任意系统运行 `python -B apps/desktop/tools/test_windows_portable.py -v`，覆盖 PE 资源、确定性归档、校验拒绝、指针写入失败、同谱系程序回退与跨谱系拒绝。此项属于静态程序和文件操作测试，Windows 运行结果另行取得。

## 候选并存演练与 V0.1 证据验收

准备同一迁移谱系的前一和当前两个 Development ZIP，记录各自的完整源码提交与归档 SHA-256。它们应来自不同提交，包含不同程序字节。另准备已经独立核验 SHA-256 的旧 004 Development EXE，供项目升级场景使用。Windows CI 可在固定 NTFS 临时目录运行便携演练。

```powershell
$tool = 'apps/desktop/tools/windows-candidate-verification.py'
$evidenceDir = Join-Path $env:TEMP ('vss-candidate-evidence-' + [guid]::NewGuid().Guid)
New-Item -ItemType Directory $evidenceDir
$candidateArgs = @('--candidate-zip', $candidateZip, '--candidate-sha256', $candidateZipSha, '--candidate-commit', $candidateCommit)
$previousArgs = @('--previous-zip', $previousZip, '--previous-sha256', $previousZipSha, '--previous-commit', $previousCommit)
$portableReport = Join-Path $evidenceDir 'portable-exercise.json'
$runtimePath = Join-Path $evidenceDir 'runtime'
$manualReview = Join-Path $evidenceDir 'manual.json'
python -B $tool exercise @candidateArgs @previousArgs --out $portableReport
```

演练实际保留两个副本、打开 Windows 不共享删除的指针句柄、确认失败切换保留旧程序、切换到候选、拒绝损坏的活动副本并回退到旧程序。它在各阶段核对独立合成 SQLite 项目及资源。演练只保留报告，临时项目及程序目录由工具回收。

在具备 WebView2 的交互式 Windows 桌面运行下面两条命令。运行器从已验证 ZIP 取出候选 EXE，发起隔离 Windows 场景，把每次启动与 EXE SHA-256 对照。`upgrade-work` 依次启动 004、候选、候选、004，并核对迁移谱系、拒绝操作对应的进程和保全摘要。另用现有独立备份与导出验证器核对合成证据。`windows-candidate.mjs` 的 debug 构建记录可单独留存。

```powershell
python -B $tool runtime @candidateArgs --legacy-exe $legacyExe --legacy-exe-sha256 $legacyExeSha --runtime-evidence $runtimePath
python -B $tool manual-template @candidateArgs --out $manualReview
```

人工复核使用相同已核验的候选 EXE。可沿用本页的暂存步骤，从 `current` 取得程序路径，带 `--exercise=<新生成 GUID>` 启动，使用另一处空的合成项目目录。逐项核对项目创建与重开、世界观、故事骨架、小说与剧本、正文版本。每个项目完成后，在 `manual.json` 填写 `status: "passed"`、`reviewer`、UTC `observedAt` 和合成证据文件的相对路径及 SHA-256。相对路径以 `manual.json` 的父目录为基准。保留候选身份及所有既有项目编号。

```powershell
python -B $tool verify @candidateArgs @previousArgs --exercise-report $portableReport --runtime-evidence $runtimePath --manual-review $manualReview --legacy-exe-sha256 $legacyExeSha --out (Join-Path $evidenceDir 'evidence-summary.json')
```

验收工具对缺项、跳过、候选身份或证据摘要不一致返回非零退出码。输出 `evidenceComplete` 时，工具已校验同一候选的便携演练、原生运行记录和人工提交材料。所有者依据治理流程复核证据来源及最终候选。

`python -B apps/desktop/tools/test_candidate_verification.py -v` 验证本工具的证据拒绝路径。在 Windows x64 NTFS 运行时还会执行原生文件锁演练。程序包和产品运行时沿用现有依赖。

## 托管 Windows 验证

源分支名以 `codex/vss-windows-package-` 开头的候选 PR 会额外运行 `portable-candidate`。任务检出该 PR 的完整 head SHA，执行便携包与证据测试，再从干净源码构建无签名的 Development ZIP。在仓库根目录也可以用同一条命令复验。

```powershell
node apps/desktop/tests/windows-package.mjs (git rev-parse HEAD)
```

该流程校验归档内容、PE 资源、源码提交、迁移谱系和程序摘要。它在新的临时程序目录暂存并选择候选，从同一份解包后的 EXE 核验 CLI、隔离的原生项目中心和 WebView2 正常关闭。任务日志输出提交、ZIP SHA-256、EXE SHA-256 和数据库版本。正式分发仍需由产品所有者批准渠道、签名主体与签名验证流程，另行取得人工验收及上述旧版升级的原生运行证据。

同仓库的 `codex/vss-upgrade-services-ci-cloud-20261213` PR 另运行 `upgrade-native-services`。它将 #78 的合并提交 `5a69299585a5d54dac89ccf48ea2858d44f4b632` 与候选分别核验并编译。旧源码临时副本仅增加测试模块。三个原生测试进程依次创建并写入登记的 004 合成工程、通过候选的真实原生服务重试升级并恢复独立副本、用同一旧测试程序核对两次拒绝。任务日志保存两个源码提交、测试程序摘要和保全核验结果。此项验证本机服务和 NTFS 绑定，交互式选取、确认文案及发行包仍由上面的 GUI 验收核验。

```powershell
node apps/desktop/tests/windows-upgrade-services.mjs <已检出固定提交的独立目录> (git rev-parse HEAD)
```

## 本机候选检查

在干净工作树用已就绪的锁定工具和依赖执行。Linux 执行打包工具单测、类型与前端测试、构建、Rust 格式、原生服务、迁移 Runner 和大型项目的 SQLite/Chromium 检查。它记录 Windows 专项缺项。可用 `--windows-cross-check` 额外检查 GNU Windows 目标编译。证据目录应在源码树外。

```bash
python -B apps/desktop/tools/windows-candidate-verification.py local \
  --commit "$(git rev-parse HEAD)" --evidence /tmp/vss-local-candidate
```

Windows x64 的完整候选检查需要已核验散列的候选 ZIP、同迁移谱系的前一 ZIP、固定 004 EXE 和所有者人工复核。交互式 Windows 桌面运行以下命令。已有同一候选的报告时，可用 `--exercise-report`、`--runtime-evidence`、`--extension-evidence` 分别重新核验实际留存证据。

```powershell
python -B apps/desktop/tools/windows-candidate-verification.py local `
  --commit (git rev-parse HEAD) --evidence "$env:TEMP\vss-local-candidate" `
  --candidate-zip $candidateZip --candidate-sha256 $candidateZipSha `
  --previous-zip $previousZip --previous-sha256 $previousZipSha --previous-commit $previousCommit `
  --legacy-exe $legacyExe --legacy-exe-sha256 $legacyExeSha --manual-review $manualReview `
  --with-extensions --require-windows
```

`local` 默认将 Cargo 的构建中间文件和最终产物放在本次证据目录。可选参数 `--cargo-target` 指向已存在的专用缓存父目录。工具按检出位置和完整提交摘要选择子目录，复用同一份源码的编译结果，保留旧提交的产物。便携构建始终使用独立临时目录。建议为 Windows 的缓存选择较短路径。

`report.json` 为每步记录状态和日志摘要，并保留提交、产品版本、逐版迁移谱系与候选 EXE 摘要。发布运行组包括包内 WebView2 启动、长文/中文输入、升级回退和既有写作、导出及备份用例。独立扩展组核验辅助窗、CLI 查询、批量编辑和章节结构。缺少原生报告时对应组保持未完成。`windowsAdmission.eligible` 要求 Windows x64、两组原生证据、人工复核及全部本机必选检查齐备。部分执行可用重复的 `--only <步骤>`，有任何受选的本机必选检查失败或无法执行时返回非零状态。

`--reuse <前次目录>` 可复用同一源码提交、同一主机平台、相同工具及步骤输入下已通过且日志摘要一致的本机检查。`--reuse-step <步骤>` 进一步限定复用范围。前端构建和大型项目测量每次重新运行，原生证据与 ZIP 每次重新核验。
