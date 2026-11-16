# Visual Story Studio FND-009 主干整合 DevelopmentReport

## A. 本轮概览

- 日期 2026-11-16（Asia/Shanghai）。FND-009 由 F02 主责，F01 执行 Git 和 CI，A01 协调，G01 独立复核。任务保持 `review`。
- 将 PR #7 接到已合入 #18 的最新主干，保留原提交和三环境隔离证据，交付供仓库所有者单独复核授权。

## B. 开发成果

- 协调两份任务板、项目状态、接续入口和统一架构共五份文档。主干单人治理、FND-007 `accepted` 和各任务前置继续生效。统一架构保留历史正文并单列本轮隔离证据。
- 原 #7 的三环境存储实现、Win32 探针、原生测试、锁文件和工作流均保留原 Git blob。原 Markdown/JSON 报告保留其实际执行时间与 SHA。
- 验证范围为 Windows Foundation 的 Development、Staging、Production 三环境。身份和独立目录用于 Foundation 存储的配置、SQLite、日志、资产。安装、Local AppData 产品路由与真实项目迁移按各自阶段验收。

## C. Git 变更

| 项目 | 本轮记录 |
|---|---|
| 最新主干 | `cfcbcc065376fb22b89f7fdc18ff6ad327ec730e`，已回读为 [PR #18](https://github.com/origami00/Visual_Story_Studio/pull/18) 的合并提交 |
| 原 #7 head | `e3f1c1759000824557c94622f707e9aae9f6bd0f` |
| 原目标与新目标 | `codex/fnd006-evidence`（`088d35bd9bf00cda8b328478be8ab47ddbf33364`）→ `main` |
| 发布分支和工作树 | `codex/fnd009-isolation`，`F:/VSS-Worktrees/fnd009-main-sync-20261116` |
| 当前详情 | [完整差异](https://github.com/origami00/Visual_Story_Studio/pull/7/files) · [当前 head 检查](https://github.com/origami00/Visual_Story_Studio/pull/7/checks) |

- 在独立工作树整合两个父提交，原提交历史继续保留，来源分支快进。最终 head、基线和两个同 head 检查的直接链接记录在 PR 正文及资料空间路线图。

## D. 质量验证

| 实际执行 | 结果 |
|---|---|
| `git fetch --no-tags origin`、`git ls-remote --symref` 与 GitHub 回读 | 退出 0，确认 #18 合入、最新 main、旧 #7 目标及检查 |
| `git merge --no-commit --no-ff <main SHA>` | 退出 1，复现五份文档冲突。解冲后无未合并项，`git diff --cached --check` 退出 0 |
| `git diff --exit-code d88b15c4d39ad873fd7983580d5fc6fcf63d4d92 <原 #7 head> -- foundation/environment-isolation .github/workflows/environment-isolation-windows.yml` | 退出 0，原本机测试所用实现与原 #7 中的同一范围一致 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1` | 退出 0。8 个必需文件、30 个唯一岗位、Windows 原生与无 Docker 约束 |
| `pwsh -NoProfile -File tests/development/test-session-evidence.ps1` | 退出 0。合成 Git 工作树及会话证据 |
| `python -B tests/development/test-codex-agent-config.py` | 退出 0。30 个岗位、9 个部门与模型/档位/项目默认配置 |
| 原 #7 CI | `e3f1c1759000824557c94622f707e9aae9f6bd0f` 的 [validate-foundation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43734682804/job/132874567227)、[isolation](https://github.com/origami00/Visual_Story_Studio/actions/runs/43734681984/job/132874565385)均成功，继续作为历史证据 |
| [当前 PR 检查](https://github.com/origami00/Visual_Story_Studio/pull/7/checks) | 发布后按 PR #7、当前 head 和 main 基线核对 `validate-foundation` 与 `isolation`。直接运行证据同步到 PR 和路线图 |

- [11 月 15 日原报告](2026-11-15-fnd009-development-report.md)记录 6 项合成集成测试、24 次所属环境写入、12 次重启后读取、48 次跨环境请求拒绝及三个库的完整性结果。原文件及 JSON 保留其实际执行与 SHA。
- 本轮本地验证范围为现有 Foundation、会话证据、岗位配置及文件一致性。当前原生验证由 Windows CI 执行。实际产品安装、覆盖升级、Tauri/CLI 接入、真实项目迁移、ACL 执行和备份恢复仍有各自的验收范围。

## E. 项目进度

| 任务 | 状态 | 接续 |
|---|---|---|
| FND-009 | review | 等待所有者复核当前 PR #7 的完整 head 与两个检查 |
| FND-007 | accepted | 沿用主干已完成的治理与合并回读 |
| FND-006 | review | #16 合入事实和同 SHA 证据保留 |
| DDP-00 | review | 保留原设计选项和准入条件 |
| FND-010 / FND-011 | blocked | 各自先决条件、试运行与最终验收证据按任务板推进 |

## F. 风险和问题

- 本轮隔离范围是 Foundation 存储服务与原生合成探针。Windows AppUserModelID 用于进程身份，直接文件访问由 Windows 用户与 ACL 管控。产品打包、安装路径绑定与正式数据访问仍按 P0-03 和迁移项目验收。
- 合入前可将 PR #7 转回草稿或关闭，从原 head 新开分支复查。获准合入后如需回滚，通过独立 revert PR 撤销 #7 在 main 的合并提交，并运行适用检查。当前合成夹具在独立临时目录运行。

## G. 下一步

1. 由所有者复核 [PR #7 完整差异](https://github.com/origami00/Visual_Story_Studio/pull/7/files)、完整 head、基线与同 head 两项检查，再单独授权合并与回读。
2. 产品集成继续按 P0-03、FND-010/011 和已批准路线图的前置条件。
