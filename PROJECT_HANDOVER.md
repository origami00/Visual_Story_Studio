# vss 开发接手入口

先读 AI影视工作室资料空间的 [vss 开发主计划](https://chatgpt.com/space/page_2b9805ca98f0819186836478b6a64855)。看“当前进度”里的下一步、直接依赖和本批交付条件即可。状态页、旧任务板和旧路线图都指向同一页。

1. 核对当前任务授权、[仓库规则](AGENTS.md)、实际分支、提交与工作区改动。只在分配的独立工作树内操作，保留用户文件。按需查[已批准决定](docs/development/ARCHITECTURE_DECISION_INDEX.md)及相关代码。
2. 接续同一批时复用已有证据，按主计划检查本次改动。遇到依赖冲突只暂停受影响部分。需要改变冻结语义时，先提出具体问题，得到所有者批准并更新相应 ADR 与版本化设计后再实施。
3. 交付时把变更、验证结果和未验证范围关联到代码提交或 PR。批次进度只在主计划更新。合入与发布遵循[仓库工作流](docs/development/GIT_WORKFLOW.md)。

如果资料空间暂时不可读，保留已知进度，依据本次明确的任务范围工作。不要把旧接管记录里的“下一步”当成新授权。

[历史接续快照](https://github.com/origami00/Visual_Story_Studio/blob/affaa715812079a9ae55821be2a50bd4a92ea818/PROJECT_HANDOVER.md) · [原始验证记录](docs/development/reports/)
