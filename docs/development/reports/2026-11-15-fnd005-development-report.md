# FND-005 DevelopmentReport 2026-11-15

任务 FND-005；协调 A01；执行 E03（PATH 与 debug）、E01（依赖与 Tauri）、B03（SQLite）；独立复核 G01。状态 review。范围是 Windows x64 隔离工具链的默认 debug 构建、启动与兼容性，不是主应用或 Foundation 总体验收。

## A 本轮概览

用户要求先处理 Rust PATH 和默认 debug 链接，再完成依赖审计与隔离 Tauri 构建/启动。本轮已执行全部上述技术验证。FND-005 从 validation 转为 review；等待工程 PR 审查，不自动标记 accepted/done。

工作分支 codex/fnd005-toolchain，基线 8d485ea5d18c14b056b475ef800fa65c4a99f195，交付 [Draft PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3)，目标 codex/unified-roadmap。原工作树和 main 未修改，PR #1/#2 未由本任务合并。

## B 开发成果

1. 新增进程级 PATH 初始化器及 PS5.1/PS7 回归。持久 User PATH 原本正确，旧 Codex 父进程缺失；每个受控构建进程及其新子进程现在可解析 Rust。
2. 建立默认 debug 的编译、PDB、运行标记、超时与进程身份检查。未更换 MSVC、关闭保护或使用 strip。旧 65 秒等待未复现，不能声称确诊了历史根因。
3. 完成直接依赖兼容审计、实际锁文件解析、前端构建和 Windows 原生构建。候选版本仅作为本轮 spike 基线，不自动冻结生产依赖。
4. 实现独立 Tauri/React 验证程序与启动脚本，使用专用 app ID、每次独立 GUID profile，真实 IPC 往返。
5. 实现 bundled SQLite WAL Online Backup/恢复合成测试。
6. 现有 Rust 1.100.0 补齐 rustfmt/clippy，编译器版本保持不变；加入 Windows 原生 CI。
7. 保存 [窗口截图](assets/2026-11-15-fnd005-debug.jpg)、[可访问性文本](assets/2026-11-15-fnd005-ui.txt)、[运行证据 JSON](2026-11-15-fnd005-runtime.json) 和 [CI 证据](2026-11-15-fnd005-ci.json)。

入口：[FND005_NATIVE_VALIDATION.md](../FND005_NATIVE_VALIDATION.md)。具体变更为 scripts/toolchain、tests/toolchain、spikes/tauri-windows、spikes/sqlite-backup、.github/workflows/fnd005-native.yml 和 docs/development 下对应审计、状态与报告。锁文件占主要差异行数；没有生产业务 scaffold 或主应用数据库变更。

## C Git 与多 Agent 交接

| 任务 | 主责 | 独立 worktree/分支 | 主要原始提交 |
|---|---|---|---|
| FND-005-PATH | E03，由 A01 执行 | fnd005-toolchain / codex/fnd005-toolchain | cb98a6d |
| FND-005-LINK | E03，Astra 承担复杂诊断 | fnd005-linker / codex/fnd005-linker | 15710a4；集成后 ea6dc5b 修正复核问题 |
| FND-005-DEPS | E01 / Sol | fnd005-dependencies / codex/fnd005-dependencies | b838f0c |
| FND-005-SQLITE | B03 / Sol | fnd005-sqlite / codex/fnd005-sqlite | 8a65a69；集成后 rustfmt |
| FND-005-TAURI | E01 / Sol | fnd005-tauri / codex/fnd005-tauri | 46b99dc、46ab104、5c95be5、3f49a01 |
| 独立审查 | G01 / Astra | fnd005-review / codex/fnd005-review | 审查报告单独提交 |

岗位临时模型安排有任务依据，不是重新做模型选型。实际启动的子代理和源码/运行记录存在；未将这些会话描述为 30 岗位已部署、云端 Codex 交付或 FND-010 验收。推理档位和 token/资源消耗未由运行接口提供，不编造数值。

## D 质量验证

| 实际命令或验证 | 结果与范围 |
|---|---|
| 未初始化 fresh PowerShell Get-Command rustup/rustc/cargo | 复现三者缺失，exit 2 |
| powershell.exe / pwsh -NoProfile -File tests/toolchain/test-toolchain-path.ps1 | 两种 shell exit 0；新子进程实际调用版本命令；幂等与持久 PATH 不变；G01 独立复核 |
| 初始化后 scripts/audit-windows-toolchain.ps1 | exit 0；Rust/Node/pnpm/Git 与已有 MSVC/SDK/WebView2 清点 |
| Test-RustDebugLink.ps1 -Cargo -TimeoutSeconds 180 | 默认 debug、PDB、标记成功；G01 复验编译 1.815s、运行 40.559s；无诊断覆盖 |
| 实际 cargo -vv / rustc --print link-args | 默认 debuginfo=2，VS2022 14.43 /DEBUG；没有 strip 降级 |
| npm / crates.io 官方元数据查询与锁文件解析 | 精确版本/engine/MSRV/peer 核对；G01 独立复核 |
| pnpm install --frozen-lockfile、tsc --noEmit、vite build | exit 0；Vite 16 模块；前端锁版本一致 |
| tauri.CMD build --debug --no-bundle --target x86_64-pc-windows-msvc -- --locked | 本地 exit 0；默认 dev+debuginfo；Cargo 29m16s、CLI 29m23.44s |
| Invoke-TauriSpike.ps1 -LaunchOnly -StartupTimeoutSeconds 180 | exit 0；7.36s 得到含实际 PID 的 Rust 回执 |
| 原生 UI 和正常关闭 | A01 实际观察截图/A11y 同 PID 282824；独立复核 EXE hash；目标窗口 Alt+F4 后 native exit 0，窗口不存在 |
| cargo test --locked --manifest-path spikes/sqlite-backup/Cargo.toml --target x86_64-pc-windows-msvc -- --nocapture | exit 0，1/1；SQLite3.54.1、JSON7、WAL4152字节、备份/恢复内容/FK/integrity/source bytes；G01 用新 UUID 目录独立运行已构建产物通过 |
| cargo fmt --manifest-path 各 spike Cargo.toml -- --check | 最终两项 exit 0；初始 rustfmt 缺失和格式差异已记录并处理 |
| cargo clippy --locked --manifest-path spikes/sqlite-backup/Cargo.toml --target x86_64-pc-windows-msvc --all-targets -- -D warnings | exit 0，1m27s |
| Foundation validator、session evidence fixture、git diff --check | 独立 G01 检查通过 |
| Windows CI [43687325835](https://github.com/origami00/Visual_Story_Studio/actions/runs/43687325835)，head b8907ec | 全部成功，Tauri 原生 debug 编译 4m37s；不是本机 UI 证据 |

运行产物：x64 PE 0x8664，EXE 12,383,232 字节，PDB 109,826,048 字节；EXE SHA256 为 B4120101A7A664EF95404F7D929BD37933CD9AE71AA7F23D1746F2A70F5D73FB。二进制来自 fnd005-tauri 工作树的格式化源提交 46ab104，集成工作树保留相同源码，构建产物未提交 Git。

## E 项目进度

FND-005 的本轮默认 debug 技术验证通过，状态 review。FND-004 仍 accepted 且不重开模型基准。FND-006/007/009/010/011 没有被本任务顺带验收；FND-011 仍须独立 QA 和人工批准。P0-02 实现仍受 Foundation 与正式依赖选择/源码校验门禁约束。

## F 风险、失败记录与未执行项

- 已运行的 Codex 父进程仍是旧环境，子进程无法反向修改它；统一入口已实测可用。正常重启后可继承已经正确的持久 User PATH，本轮未为了此事关闭用户会话。
- 历史默认链接等待本轮没有复现；新构建辅助程序和小程序启动曾有约 30–60 秒延迟。原因未确诊，本地首次 Tauri 编译 29m16s，不能声称性能问题已解决。
- 原 pnpm 脚本调用丢失 Cargo 分隔符，Tauri exit 2；改直接 CLI shim 后实际 Cargo --locked 被核验。
- G01 找到并修正超时脚本的进程身份/日志边界，以及 CI 纯 PowerShell LASTEXITCODE 空值导致提前退出问题。
- 首次遮挡状态的截图没有正确显示目标；已激活目标窗口重新观察，仅保存确认过的目标 JPEG，未归档错误背景画面。
- Release、MSI/NSIS、签名、其他 Windows 主机安装、本轮 Tauri 完整一键构建 wrapper 的独立重复构建没有执行。实际构建执行的是同一底层锁定 CLI 命令；LaunchOnly wrapper 已执行。
- SQLite 单写者夹具通过不等于并发、中断、磁盘不足或生产恢复；历史 67 项 P0/D10 测试未重跑，未修改任何正式创作项目。
- SQLx0.9 与 rusqlite0.42 的 SQLite links 约束冲突已登记，保持独立依赖图；未验证 Dashboard SQLx 运行或做全量安全扫描。

## G 下一步

最终 [G01 独立审查](../reviews/2026-11-15-fnd005-review.md) 已归档，受审快照 aa5a95b。审查确认截图、实际 EXE/hash、IPC、JSON/路径和状态一致，无未解决阻断发现；这仍不等于 GitHub approval 或 Foundation 接受。

独立审查本轮代码、证据与 PR 最新 CI；由项目治理流程决定 FND-005 接受。随后可推进 FND-003-DEPLOY、FND-006、FND-009，并处理 FND-007。Release/签名/安装升级归入后续发布验证，慢启动另立性能诊断，不用本轮成功掩盖这些边界。Foundation 整体通过后再进入 MigrationRunner；其 14 项契约仍保持有效。
