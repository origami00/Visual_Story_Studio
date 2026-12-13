# VSS 云端接续

VSS-CLOUD-SYNC · 2026-12-13 · 产品研发状态 `deferred`。本文件只用于恢复已授权的工程现场。正式排期见 [唯一开发主计划](https://chatgpt.com/space/page_2b9805ca98f0819186836478b6a64855)。新会话须依据所有者最新指令决定是否开始。

## 获取正确的源码

选择私有环境 `VSS-Persistent-Dev` 和 `origami00/Visual_Story_Studio`，起始分支为 `codex/vss-persistent-dev-20261213`。先读仓库 AGENTS.md，再查 [完整提交和快照路径清单](branches.json)。入口以第四批导出分支 `44fb266400d211fb8597e189a700a215846d6b7a` 为父提交，仅添加迁移和技能资料。第三批经过所有者验收，#78 已合入 `5a69299585a5d54dac89ccf48ea2858d44f4b632`。授权已用完。

云环境可能只检出入口分支。开始一项工作时先读取清单中对应分支的完整 SHA，核对 GitHub 和实际工作树。其他模块保留在独立分支，切勿按清单顺序整批合并。WIP 分支各含一次对原工作树的独立快照。清单中的空格加 M 表示修改，A 加空格表示已暂存新增，两个问号表示原来未跟踪。原始工作树的这些状态在本机保留。详细验证报告、原始合成数据库和 Windows 程序留在交付机。

## 结点与依赖

下表省略分支前缀 `codex/vss-` 和日期后缀 `-20261213`。分支名及 SHA 以 JSON 为准。

| 范围 | 读取来源 | 待接续工作 |
| --- | --- | --- |
| 第四批 | export、close-guard | 导出树已含 autosave 的 915dca2，不重复摘取。先审查 1c72ffd 的关窗保护并复测确认窗口，再构建最终候选。B 程序来自 4f40a66d，晚于 B 的源代码尚未完成实机交付。 |
| 第五批 | cloud-wip-backup、cloud-wip-project-center | 两个快照已分别含各自的 backup、project-center 已提交历史。恢复未完成的接线，复核 004 → 005 → 006 的身份、备份与中断恢复，保留 001–005 原始脚本。验证同机备份、作品归档及恢复、副本与本机登记隔离。 |
| 第六批 | editor-ui、export-writer、cloud-wip-replace-eol、reader-assist、cloud-wip-writing-stats | replace-eol 以上游 replace 为基础。检查混合换行边界。批注需正式迁移及指纹，唯一锚点更新入口应覆盖单章保存和批量替换的 Command::record。未核准不得对 004 直接增表。 |
| 第七、八批 | structure、structure-ui、scenes | 先完成作品模板和结构事务，再以稳定节点、正文关联 ID 接入场序，保持独立正文可写。 |
| 第九、十批 | screenplay | 正文变体和剧本文档需要按类型分派读写。旧版读取器会拒绝同作品第二份活动文档，先验证兼容性。 |
| 第十一、十二批 | worldbook、cloud-wip-characters | 区分项目级事实、提案、人物引用与作品归属。人物窄屏测试曾超时。保留未验证修改。 |
| 工作区 | layout | 单窗口模板独立提交，尚需主程序集成与原生验证。 |

## 技能与环境核验

从入口分支仓库根目录运行 `python3 scripts/cloud/vss_skills.py` 校验 [文件指纹](skills.json)。项目级技能在 `.agents/skills`。需要跨分支使用时，在专用云环境的一次性设置中执行 `python3 scripts/cloud/vss_skills.py --install`。该命令仅复制四项项目技能和 37 个命令技能到当前云用户的技能目录，已有同名内容不一致时中止。不得把本机密钥、令牌、云端授权或整个用户目录上传。

- `tdd` 用于行为测试与回归。
- `playwright` 保留 CLI 和配套资料，入口脚本路径已适配项目目录及云端用户目录。要执行还需 npx、Playwright CLI 及浏览器运行时。
- `write-page` 保留 Pages 编辑工作流和参考文件。云端须另行核实 Pages 工具和资料空间权限。没有连接时保留待回填项，不虚报页面更新。
- `windows-desktop-e2e` 保留 Windows 验收规程，实际执行须在 Windows 的隔离测试项目中进行。

工具版本沿用现有审计和锁文件。Node 22.19.0、pnpm 11.7.0、Rust 1.100.0。Linux 可承担前端、纯逻辑和静态检查。Windows x64、NTFS、WebView2、Word、安装与升级验收回到本机。只用隔离合成材料，禁止生产数据和 Docker 依赖。

仓库的 30 个岗位定义与并发数是不同配置。原有 .codex/config.toml 保留只读默认值和 12 的并发配置。新的 50 名上限及 Persistent 模式由所有者在新对话中指定，届时核对平台实际值。此分支不修改权限或启动工作。后续任何 PR 都须单独获得所有者对完整 head 和合并方式的授权。

## ECC 2.2.3

固定来源为 [ECC 的上游提交](https://github.com/affaan-m/ECC/commit/4adeee6732a12d1540f49a4d50a38ce8c97f9a53)。版本名相同的发布标签中只有 293 项原生技能，使用 [ECC 技能指纹](ecc.json) 辨认准确版本。云端安装脚本准备 328 项原生技能，复用已有的 windows-desktop-e2e。入口分支另有 37 个 Codex 命令技能，正文按官方 commands 目录逐一比对，并保留 [MIT 许可](ECC-LICENSE.txt)。

在专用云环境完成初始化后运行以下检查。它核验 365 个 ECC 入口文件和项目技能资源，四项项目技能中有一项与 ECC 重合，合计 368 个不同的技能名称。当前会话支持哪些技能还要查看会话目录。hooks、MCP、外部账号、模型和商业服务未随此安装启用。

    python3 scripts/cloud/vss_skills.py --verify-ecc
