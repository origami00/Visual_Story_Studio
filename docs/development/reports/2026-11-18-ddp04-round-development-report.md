# 2026-11-18 DDP-04-ROUND DevelopmentReport A–G

## A 本轮概览

DDP-04-ROUND 的候选状态为 `review`。D01 主责前端，C02 主责配对 API 和证据读取，E03 主责 Windows 启动器和临时库夹具。G04 执行独立浏览器复验，F02 独立核对安全边界，A01 集成、核验和送审。范围是开发驾驶舱首版每轮面板的只读界面。 [Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43)

基线为 `ebd054aa106061966b65740096b0b0886437b584`。所有者已复核 PR #41 的指定 head `2359de620f6ccdb237b36cfcd49ddfc46dd39bc0` 并授权合入。GitHub 证实已合并，主干 Foundation 成功。完成 T04 实物与六份日志摘要核对后接续实施。 [PR #41](https://github.com/origami00/Visual_Story_Studio/pull/41) · [主干验证](https://github.com/origami00/Visual_Story_Studio/actions/runs/44232431248) · [T04 复现与证据](../audits/t04-frontend-probe/README.md)

## B 开发成果

- Windows 服务从受信 `dist` 加载三个固定资源并在同一回环源提供页面和 API。浏览器申请 90 秒有效的配对码，经核验过的本机终端通过私有 stdin 批准，浏览器一次性领取 300 秒只读令牌。令牌绑定服务实例、环境、项目和数据库代次，并留在页面内存。
- 项目、会话、任务和证据在同一 SQLite 快照读取。工作台显示环境、观测时间、连接状态、当前轮次、任务详情、会话历史和证据。当前轮次取编号最大的未完成会话。证据公开字段为 ID、类型、可信等级、采集时间和退出码。
- 浏览器以每文档独立的 IndexedDB 缓存，在一次事务内提交快照和游标。真实离线事件中止当前流，界面保留最后一次观测，重连使用已提交的 `Last-Event-ID`。410 重取快照，401/403 清除显示并停止续流。 [运行方式](../../../dashboard/service/README.md)

## C Git 与变更

集成分支为 `codex/ddp04-round-engine-20261118`。本报告对应代码和浏览器验证版本 `5713f6534b7f2f6331df2f9a458db3f80d56fa4e`。最终送审 head 及同 head CI 在 PR 与统一路线图记录。

| 切片 | 实施来源或接续 | 变更路径 |
|---|---|---|
| T04 / 前端工具链 | `2b935c3bb3d8458ca67802671aca40dd21b7e692` | `docs/development/audits/t04-frontend-probe/` |
| D01 / 浏览器 | `410e37e2b0a8fc8d8a95f1b6934e1ed4fcd8f7fc`、离线修复 `ec8ef0dbf72a45fb95a212c3ba453ccaf6b424d0` | `dashboard/web/` |
| C02 / API 与快照 | `f86e8a020aafd1464bc3f4ddc7851437a4b8ab31`、`9d04a2e98f9414f75441bbfd461a4c69ad84166e`、严格 JSON 修复 `f500dec3b91b95d2d9bdf6495258b248fc699da1` | `dashboard/service/src/api/`、`dashboard/service/src/store/replay.rs` |
| E03 / Windows 启动 | `e0305ca85ee272441f92d2b98f5e2c38a67bf611` | `scripts/dashboard/start-dashboard.ps1`、`dashboard/service/src/main.rs`、`src/runtime/` |
| G04 / 集成 QA | `c77b03b806cb08a557708aedc8b39a7abda7cfa3` | `dashboard/web/e2e/` |
| A01 / 接续 | 当前送审分支 | 服务 README、任务板、状态、接续入口与本报告 |

Rust 锁与基线相同，SQLite 证据扩展是现有版本 1 的读取投影。主干有回滚需要时可由所有者按 PR 流程撤回本轮，随后使用基线的原生模式提供既有 API。

## D 质量验证

Windows x64 使用 Rust 1.100.0、Node 22.19.0、pnpm 11.7.0 与 Edge 157.0.4341.60。前端锁文件与 T04 的 Git blob 字节一致，SHA-256 为 `861bf440804dfe9ba12ce3f6d3a3c24399b0e2ceab1c8baf77d3a5264d292439`。验证从受控工作树复用原生工具链及 Rust 本机缓存。

| 实际命令 | 实测结果 |
|---|---|
| `pnpm install --frozen-lockfile --registry=https://registry.npmjs.org` | 退出 0 |
| `pnpm typecheck`、`pnpm test`、`pnpm build` | 全部退出 0，Vitest 13/13，构建产出三个白名单文件 |
| `cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1` | Debug 49 项通过，另有显式调用的浏览器夹具 1 项 |
| 同一 Cargo 命令加入 `--release` | Release 49 项通过，另有显式调用的浏览器夹具 1 项 |
| `cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check`、`cargo +1.100.0 clippy --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 --all-targets -- -D warnings` | 全部退出 0 |
| `node dashboard/web/e2e/runtime-browser.mjs`，各用独立临时库跑已填充及空项目 | 已填充项目 14 项、空项目 10 项，退出 0，Rust 子进程均正常退出 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py`、`git diff --check` | 全部退出 0。PowerShell 解析器也接受启动脚本 |
| `pnpm audit --prod --json --registry=https://registry.npmjs.org`、`pnpm audit --json --registry=https://registry.npmjs.org` | 生产包图退出 0，全图退出 1，保留一项高危开发依赖公告 |

G04 实测私有终端配对、真实项目快照与跨项目证据过滤、原生写入事件与实时显示、IndexedDB 中止和重放、离线重连、各标签页与刷新隔离、键盘配对与 200% CSS 缩放。401、403、410 的浏览器恢复路径由测试定点注入流响应。首轮切换离线后界面仍显示实时。D01 补充浏览器离线事件处理后，G04 再次验证了断线与续读。F02 发现配对解析接受非对象 JSON，C02 补上对象校验，F02 回读修复，G04 测试实际 HTTP 拒绝路径。F02 对离线修复和前端凭据、缓存、权限边界完成独立源码复核。 [浏览器命令与环境](../../../dashboard/web/e2e/README.md)

| 本机证据文件 | SHA-256 |
|---|---|
| `browser-final-populated.log` | `f0fa3459749882b87c1561d76ace728a789a64a0f1cd3adf84e48e8f4ce44cc4` |
| `browser-final-empty.log` | `ed8a33f46a27574bfb2c58ce7456f57e91151b48b93f2c41df65752b57d5e4a9` |
| `local-candidate-debug.log` | `d5a3666f9e319e8b353750eb9ec243eb581c523607c4fd822b611cdd043a1889` |
| `native-release-release.log` | `5a80067efd932865ad383711c3a93da3012a6380d749deafdf76b27f55f622c2` |

A01 另以 `Export-DevelopmentSession.ps1 -TaskId DDP-04-ROUND -RoleId A01` 导出同代码版本的 Git 观察回执，退出 0。本机证据、命令回执和合成界面截图保存在 `F:/VSS-Worktrees/ddp04-round-evidence-20261118`。Rust 验证在同一集成工作树的先行提交执行。最终实现版本中的 Rust 源码、锁和启动器与其一致。GitHub 保留原有 Foundation 门禁，计算密集的原生及浏览器验证在本机运行。

## E 项目进度

开发驾驶舱首版的 DDP-04-ROUND 为 `review`。完整 DDP-04 的十页面验收及 DDP-05-ROUND 的本地采集尚待推进。其他主线进度以统一路线图为准。 [统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)

本轮计划五个岗位切片。四个独立实现和测试切片先行，F02 在集成后开始复核。计划 5，满足依赖 5，派发 5，启动 5，峰值 4，交付 5，阻塞 0，最终失败 0。本轮合格独立切片数低于 12，并发上限沿用前轮实测记录。写入边界通过隔离工作树、限定路径及 Git 回读约束。本机运行权限由父会话继承。Rust 和浏览器验证按资源分时执行。

## F 风险与验证范围

- `picomatch 4.0.7` 的高危公告仍待修复。2026-11-18 核对官方 npm 的最新版仍为 4.0.7。受控构建使用固定仓库、配置和路径，运行态由 Rust 提供编译资产。发布前复核补丁、资产来源和最终依赖边界。 [GHSA-fc5q-39xc-vjpf](https://github.com/advisories/GHSA-fc5q-39xc-vjpf)
- 本轮浏览器验证使用临时 SQLite 和私有控制器。真实用户目录、交互式 PowerShell 启动手验、打包安装、其他浏览器、屏幕阅读器和完整性能基线留待发布范围验收。此处验证的是 CSS 200% 重排。
- 断线期间显示最后一次观测并标记断线。认证撤销在收到服务拒绝后反映到页面。启动资产信任目前依赖受控的本机构建目录，发布资产的完整性证明待补。

## G 接续

所有者复核指定 PR 和完整 head。经授权合入后回读主干及 CI，再推进 DDP-05-ROUND。E03 主责受信工作树 Git 读取及带源码版本的测试和构建证据导入，G03 用两个合成工作树验收路径范围、排除项与失败诊断。 [ROUND 准入](../dashboard/DDP-00-ROUND-ADMISSION.md)
