# Codex Agent 部署手册

任务 FND-003-DEPLOY；主责 A01，审查 G01。以[正式部署接续说明](https://chatgpt.com/space/page_6af946e235c0819195a5a8a7781ce857)、[岗位注册表](AGENT_ROSTER.md)及[派发协议](AGENT_TASK_PROTOCOL.md)为准。本地核验客户端为 Windows 上 Codex 桌面安装随附的 `codex-cli 0.169.0-alpha.11.1`。

## 配置与发现

- 每个岗位用 `.codex/agents/vss_<小写岗位号>.toml` 定义。Codex 按独立 TOML 文件的 `name` 注册；用 `vss_a01` 等项目专有名称调用，不使用显示名或内置 Agent 代替。
- 实测使用 `name`、`description`、`developer_instructions`、`model`、`model_reasoning_effort` 和可关闭能力的 `[features]`。项目级限制在 `.codex/config.toml`，无需再用旧的 `agents.<name>.config_file` 重复注册。开发指令给出岗位职责、输入、范围、结果和升级规则。
- 同一份配置随分支进入 Git；只打开已有的旧分支不会取得这些岗位。使用工作树所在的项目启动新会话，确保主仓库已受信任。首次打开生疏来源的 checkout 时先审查配置和项目指令；不靠脚本持久改变用户信任。Worktree 的信任判断可指向主 Git 仓库，而项目配置来自当前工作树。
- 项目默认允许每个父会话开放 12 个子会话，派发深度为一层。已完成且尚未关闭的子会话会占用名额。A01 子会话分析依赖并交回派发建议，由调度主会话按资源与任务隔离条件派发。更大的任务峰值使用经核验的会话级设置。
- 四模型映射沿用已批准岗位表。Astra 用 `high`，Sol/Terra 用 `medium`，Luna 用 `low` 作为本次部署的默认档位；本机 App Server `model/list` 确认对应档位可用。以子会话实际记录核实模型和档位。不要通过比较模型效果来复做选型。

## 权限边界

| 边界 | 实际控制 | 使用要求 |
|---|---|---|
| 默认文件和命令 | 受信任项目的新会话默认 `read-only`、`never`、非登录 Shell 和关闭 Web 搜索；子会话继承父会话权限 | 在桌面权限选择或启动参数中确认实际值。父会话用全权限启动时，岗位文件不会降权；当前已打开的会话不会因提交配置而切换权限 |
| 岗位工具 | 岗位配置关闭 Apps、插件、记忆和请求权限工具；自定义 MCP 仍可能由父会话继承 | 只读运行验证不用连接器；关闭不需要的 MCP、插件和 hooks。Shell 网络关闭与 ChatGPT 模型请求是不同路径 |
| 工作树和路径 | 沙箱控制本地工具权限；允许路径由任务协议约束，工作树与分支由 Git 隔离 | 只读不代表限制读取范围。禁止接触正式创作数据和凭据；需要更强的读隔离时使用隔离环境或主机权限，待 FND-009 验证 |
| 获准写入 | 本次所有验证均只读；将来的实现或报告写入另行指定任务、工作树和所需父会话权限 | 启用写权限前核对授权；权限宽于任务范围时用实际差异和独立复核检查边界 |
| Git 与审批 | 只读沙箱不是 GitHub 分支保护 | 不直接推送 main、不自批、不自合并；FND-007 的远端强制门禁仍需单独验证 |

参考 OpenAI 的[自定义子 Agent](https://learn.chatgpt.com/docs/agent-configuration/subagents)、[设置参考](https://learn.chatgpt.com/docs/config-file/config-reference#multi-agent)、[沙箱和审批](https://learn.chatgpt.com/docs/agent-approvals-security)与[项目指令](https://learn.chatgpt.com/docs/agent-configuration/agents-md)。

## 运行与复验

1. 在桌面选择包含本分支的工作树、新建该项目的本地会话，选择只读权限，按需要关闭可能产生副作用的连接器。受控验证要核对实际 `approval_policy = "never"`。如需非交互运行，使用随桌面安装的 `codex exec --strict-config --sandbox read-only --json`，以 `-c approval_policy='"never"'` 固定本次审批模式；关闭不需要的 MCP、Apps、插件、hooks、记忆与 Web 搜索。
2. 明确要求调用 `spawn_agent` 的 `agent_type: "vss_a01"`，以不复制父对话的模式启动，不传 model/effort 覆盖；给出读取任务板、报告主责/审查人/依赖、不写文件的任务。等结果返回后关闭子会话。
3. 由操作员用 App Server `config/read` / `thread/start` 核对配置来源和父会话权限；查本次运行的子会话 `session_meta` 和 `turn_context`，确认角色、实际模型、档位、只读和执行结果。日志只保留必要字段，绝不提交完整会话、认证状态或私有数据。
4. `python -B tests/development/test-codex-agent-config.py` 检查 30 个 TOML 定义及映射。手动运行 `python -B tests/development/check-codex-agent-discovery.py`，用本机合成响应读取真实客户端发出的角色声明，不调用模型。运行 `python -B tests/development/check-codex-windows-readonly.py`，应读到 AGENTS.md 首行并拒绝创建唯一合成文件；脚本以底层退出码 29、访问拒绝标识和目标未创建三项确认拒写。客户端升级后复验这些检查及 A01 的受控启动。

当前逐岗状态与真实启动范围见[部署状态](AGENT_DEPLOYMENT_STATUS.md)。回退时撤回本 PR 的角色文件、项目默认配置与对应验证入口；已有会话按启动权限运行，应用回退或更新后使用新会话。没有产品数据库迁移。
