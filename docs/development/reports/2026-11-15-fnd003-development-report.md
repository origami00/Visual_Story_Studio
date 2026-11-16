# FND-003-DEPLOY 开发报告

## A. 本轮概览

- DevelopmentSession：`823fd874-0ecf-4d48-8591-6181730c8282`；2026-11-15（Asia/Shanghai）；Foundation。
- 任务：FND-003-DEPLOY；主责 A01，独立审查 G01；状态 **review**。
- 目标：确认当前 Codex 发现机制及实际权限，先跑通 A01，再按已确认四模型方案登记并验证 30 岗位。
- 资料：本轮从资料空间取得用户列出的 12 份唯一页面的完整正文（接续包重复一次），复核[部署接续](https://chatgpt.com/space/page_6af946e235c0819195a5a8a7781ce857)、[驾驶舱设计](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43)、[统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)与 [ADR-010](https://chatgpt.com/space/page_6ff1513aa2988191bbf2971ef4965604)。沿用[上轮主应用逐节核对](../audits/2026-11-15-source-audit.md)，核实 SQL 新增 ADR-010 澄清覆盖旧的无 Work 例外。本轮无产品架构或 ADR 决策变更。

## B. 开发成果

- `.codex/agents/` 增加 30 份岗位 TOML，沿用 9 部门的角色、四模型和原职责。A01 首先实际运行，然后分批补齐；四模型各有一个代表岗位真实启动：A01、A03、D01、H01。G01 另独立启动并审查交付。
- `.codex/config.toml` 规定新会话默认权限和调度限制；岗位提示词描述工作范围，沙箱由父会话提供。
- `tests/development/` 提供静态校验、实际发现和 Windows 只读检查，静态项进入 Windows Foundation CI。新增[部署手册](../CODEX_AGENT_DEPLOYMENT_GUIDE.md)、[派发协议](../AGENT_TASK_PROTOCOL.md)与[30 岗位状态表](../AGENT_DEPLOYMENT_STATUS.md)；更新根状态、交接、任务板和统一路线图当前条目。
- 主应用数据库、业务实现、Dashboard 运行服务均未变更。

## C. Git 变更

- 原工作树 `foundation/bootstrap` HEAD `9868b68e078ff526bd1138b8be1778221dd4a696` 与远端一致且干净。
- 本任务从 [Draft PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3) 的 `862762b35ea17717d78b6d5f84185bfa19902808` 分支至 `codex/fnd003-deploy`。以该基线比较部署专属差异。
- 实现提交 `b3c1e98cef4095e587f18a5fe6c73ba0ffbc67dc`；[Draft PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4) 按堆叠流程交付，未合并或自批。后续提交保存 G01 的审查与新增的复验入口。

## D. 质量验证

| 命令或接口 | 实际结果 |
|---|---|
| `codex --version`；App Server `generate-json-schema --experimental`、`config/read`、`thread/start`、`model/list` | 0.169.0-alpha.11.1；受信项目来源、根 AGENTS.md、只读且 Shell 网络关闭、never、四模型与对应档位得到确认。未使用模型比较任务 |
| `codex exec --strict-config --sandbox read-only --json`（真实 `spawn_agent`） | A01/A03/D01/H01 的会话记录均显示预期角色、模型、档位和 read-only / never。禁用 hooks、Apps、插件、记忆和 8 个检测到的父 MCP 设置；不传模型/档位覆盖给子岗位 |
| `python -B tests/development/check-codex-windows-readonly.py`（实际 `codex sandbox -P :read-only`，本机 unelevated） | 检查退出 0；底层读取 AGENTS.md 退出 0，创建唯一合成文件被拒，底层退出 29 返回 `NewItemUnauthorizedAccessError`，合成目标未创建 |
| `python -B tests/development/test-codex-agent-config.py` | 退出 0；30 份配置、9 部门、模型/档位和项目限制通过 |
| `python -B tests/development/check-codex-agent-discovery.py` | 退出 0；客户端真实角色声明 30/30，未受信任为 0；本地合成响应，无模型工作量 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1` | 退出 0；8 份必需文件、30 岗位、Windows 和无 Docker 约束 |
| `pwsh -NoProfile -File tests/development/test-session-evidence.ps1` | 退出 0；脏/分离工作树、命令来源、安全输出及反例 |
| `git diff --cached --check` | 修正 Markdown 行尾空格后退出 0 |

[Windows CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43693125312) 实际通过实现提交 `b3c1e98` 的 Foundation、会话夹具和岗位静态校验。G01 [独立审查](../reviews/2026-11-15-fnd003-g01-review.md)复核了该提交、复跑静态校验与 diff 检查，无 P0–P2 阻断项；针对 P3 补充了可复跑的原生探针并实测通过。合并所需的正式 GitHub 审查及后续 HEAD 检查见 PR。

[Agent 运行收据](2026-11-15-fnd003-agent-runtime.json)记录真实会话 ID、UTC 开始/结束、配置指纹、权限和失败/重试；不提交原始对话日志。会话履历是实际运行证据；子会话汇报的文档读命令结果另作归因。A03 返回核对结果后已请求关闭，子日志无完成事件，结束时刻留空。版本验证和只读测试没有运行 Rust/Tauri、迁移、Dashboard 或真实工作区写任务，这些不是本任务交付物。

## E. 项目进度

| 主线 | 状态及本轮进展 |
|---|---|
| A 主应用 | P0-01 accepted；P0-02 in_progress。D10 002/003 的历史 67/67 属固定基线，当前未重跑；MigrationRunner 仍受 Foundation 和迁移源码门禁约束 |
| B 开发驾驶舱 | proposed。保留设计 V1.0 与 INT-002 的桥接证据，本报告是版本化输入；独立本地服务、SSE 和 DDP-01..09 尚未交付 |
| C 多智能体 | FND-003-DEPLOY ready → review；FND-004 accepted。FND-005 的真实 Windows debug 验证仍为 review。FND-006、007、009、010、011 的验收要求不变 |

## F. 风险和问题

- 自定义岗位继承父会话权限并可继承其 MCP。项目默认是只读；需要从本机实际会话核对。未测试桌面图形界面的权限切换、写路径 ACL 和真实创作数据隔离。
- Windows 阅读中文时，A01 首次 shell 读出现编码问题，改用 Python 读取；H01 第一次结果不可判读，第二次以 `python -X utf8` 读取成功。初次 CLI 参数错误（对带名称的 MCP 配置键加了额外引号）在创建会话前失败，纠正后正常。
- 六并发为配置上限，FND-010 尚无并行写任务和接管证据。远端 `main.protected=false`；独立 PR 审查不由本次内部模型复核或 CI 替代。

## G. 下一步

- 交付状态保持 review；已保存 G01 审查范围、后续验证及 CI 证据。继续走独立 GitHub 审查。
- 下一可执行 Foundation 任务是 FND-006：现有云端仓库连接 → 单个隔离任务分支 → PR/CI → Windows 复验。FND-007 治理仍需所有者处理；随后按既有依赖验证 FND-009、FND-010，并取得 FND-011 独立 QA 和人工批准。
