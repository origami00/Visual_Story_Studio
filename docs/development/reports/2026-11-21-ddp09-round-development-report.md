# DDP-09-ROUND 首版验收记录

## A 本轮概览

2026-11-21，G05 主责，G01 技术复核。以所有者已授权合入的 `787240c4ceb3fd485923988183c4baa8cad60218` 为基线。DDP-07-ROUND 为 `validation`，DDP-09-ROUND 为 `in_progress`。 [PR #45](https://github.com/origami00/Visual_Story_Studio/pull/45) · [主干 Foundation](https://github.com/origami00/Visual_Story_Studio/actions/runs/44750722486/job/136337598250) · [首版准入](../dashboard/DDP-00-ROUND-ADMISSION.md)

## B 本轮成果

- 在同一合成 SQLite 库验证 Windows 原生服务正常关停和强制终止。第一进程封存两个报告修订，Edge 记住游标 16，浏览器断开后提交任务事件 17。后续同源用例复用首个进程的监听端口和 Edge 浏览器上下文。第二进程复用同一项目、实例及数据代次，旧凭据返回 401，新配对能打开两版 A–G。协议读端用原 `Last-Event-ID` 仅补读事件 17。
- 两个修订的完整报告、来源索引、截止序号 12 和 15、SHA-256 与 UI 文本在前后两次运行一致。报告关联的合成任务保持 `ready` 和版本 0。强制终止用例观察到首进程 `SIGKILL`，第二进程退出 0。
- 云端候选由临时标准用户运行原生回归、Edge、故障恢复及 Development/Staging 发布版启动验证。私有 GitHub 云端用例使用同仓库工作流的只读凭据，原生 WinHTTP 查询当前 PR、分支规则及该 head 的检查。数据落在合成项目库。

## C 版本和边界

[PR #46](https://github.com/origami00/Visual_Story_Studio/pull/46) 目标 `main`。初版联合恢复运行对应 `1b34ae53df1c2e6a51b2a8735dad6da838886cfc`。本记录所在分支增加强制终止、性能取样和标准用户云端执行。最新 PR head、独立 QA 和作业结果以 PR 当前记录为准。测试变更可通过撤销 PR 恢复，数据库迁移与依赖锁保持原版本。

- `dashboard/service/Cargo.lock` SHA-256 为 `142c2e4431c1201be510d91f1688d5f00f57981af427b74d7944fbbb2d6115f6`。
- `dashboard/web/pnpm-lock.yaml` SHA-256 为 `31e47626c52982bbab927661f0aa124c906101c0b5a24534a78b10a666b68c94`。

## D 验证和证据

| 命令或运行 | 实际结果 |
|---|---|
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py` | 全部退出 0 |
| `pnpm.cmd install --offline --frozen-lockfile --registry=https://registry.npmjs.org`，随后 `pnpm.cmd typecheck`、`pnpm.cmd test`、`pnpm.cmd build` | 类型检查、37 项 Vitest 与生产构建成功 |
| `cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check`、`cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc --lib --no-run --message-format=json` | 本机 Windows x64，初版编译和格式检查成功 |
| `node dashboard/web/e2e/runtime-browser.mjs`、`node dashboard/web/e2e/restart-browser.mjs` | 初版原生夹具。Edge 157.0.4341.60 分别通过 20 项报告回归与 5 项联合恢复检查，均退出 0 |
| `node dashboard/web/e2e/restart-browser.mjs --force-stop` | 同原生夹具，使用后续浏览器驱动。强制终止后的两个报告及漏读事件均恢复，命令退出 0 |
| `node dashboard/web/e2e/profile-round.mjs 20` | 本地 20/20，错误率 0。使用初版原生夹具与后续采样脚本，服务和前端产品源码相同 |
| [第一次 Windows 专项运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/44863670736/job/136722454627) | 初版云端发现托管账户创建对象的 owner 与当前用户 SID 不符。原生 libtest 102 通过、13 失败、2 忽略，后续浏览器及启动器步骤跳过。该 head 的 [必需 Foundation](https://github.com/origami00/Visual_Story_Studio/actions/runs/44863670687/job/136722454588) 已通过 |
| [第二次 Windows 专项运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/44864161845/job/136723978272) | 发布构建、前端与标准用户 115 项原生库测试通过。三项报告集成在 Git 配置入口拒绝。相同测试在本机用 Git 安装根的 bin/git.exe 复现退出 101，使用产品支持的 cmd/git.exe 成功退出 0。后续固定该入口，独立记下各测试组结果 |
| [第三次 Windows 专项运行](https://github.com/origami00/Visual_Story_Studio/actions/runs/44864961494/job/136726474965) | 固定 `2c918a3fb710935e9a4acb504ef2f98d741f732c`。标准账户运行 152 项原生、37 项 Vitest、20 项 Edge 报告断言和两种重启，均成功。Release Development 4310 连续两次为同一实例，Staging 4311 为独立实例。额外私有 GitHub 只读检查及 20/20 托管合成样本成功。该版联合重启仍由各进程单独分配端口 |
| 同源联合重启 | 本地 MSVC x64 Rust 1.100.0、实际 Edge 157.0.4341.60，正常与强制终止各 5 项通过。第二个进程使用首个回环端口，Edge 在同一浏览器上下文重新配对，回读同一库的两版报告并由游标 16 读到事件 17。当前 head 的同源云端证据见 PR |

本地性能使用 Windows x64 10.0.26100、AMD Ryzen 7 7840H、16 逻辑处理器、约 15.2 GiB 可见内存、NTFS 固定磁盘、Node 22.19.0 与 Edge 157.0.4341.60。每次使用新的合成目录，再重开同一库。取样时可见 2 个任务、2 个会话、6 条证据。下列为端到端上界，单位毫秒。

| 本地指标 | P50 | P95 | P99 / 最大 |
|---|---:|---:|---:|
| 新库启动含播种 | 408.9 | 539.8 | 556.4 |
| 现有库重启 | 56.5 | 63.4 | 65.3 |
| 首次导航至可用任务视图含配对 | 1211.2 | 1424.2 | 1450.0 |
| 重启后导航至可用任务视图含配对 | 1151.4 | 1176.7 | 1389.3 |
| 事件命令往返 | 6.0 | 6.6 | 7.4 |
| 修订命令开始至浏览器持久化游标 | 223.3 | 249.4 | 254.8 |
| 快照 HTTP 往返及读取 | 14.7 | 16.6 | 23.9 |

## E 三线状态和审查

| 主线 | 状态 |
|---|---|
| 主应用 | P0-02 保持 `in_progress`。本轮依据统一路线图衔接，实际工作集中在研发库与驾驶舱 |
| 驾驶舱 | DDP-07-ROUND 为 `validation`。DDP-09-ROUND 的同库恢复已在本地验证，当前云端修订与首版验收继续 |
| 多智能体 | 最近一次启动核查观测到 12 路同时活跃，12 项返回。G01 已独立复核初版固定提交并确认快照查询修订。最终候选须独立复核 |

## F 验收边界与风险

性能取样覆盖这一小型合成场景。OS 冷缓存、服务内部精确计时、大规模负载和较长运行仍需各自的运行证据。真实私有 GitHub 只读权限、标准账户云端隔离、已合入版本的运行、正式所有者验收分别记录。现有配对、数据库所有者与 DACL 校验持续生效。

## G 接续

回读当前候选的 Foundation、Windows 实验作业和 G01 证据，处理任何失败。合并按仓库所有者对指定完整 head 的书面授权及 main 规则执行。合并后核对文件树和主干检查，再由所有者决定 ROUND 正式启用。完整 DDP-09 仍依其父阶段计划推进。 [Git 工作流](../GIT_WORKFLOW.md) · [运行与复现](../../../dashboard/web/e2e/README.md)
