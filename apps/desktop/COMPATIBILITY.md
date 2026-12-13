# Windows 开发版兼容性记录

## 第四批作品导出

第四批不改变 Development 身份、SQLite 004 和既有迁移字节。前端仍采用项目锁定的工具链，离线安装复用了 48 个包。Rust 的两项新增直接引用在第三批锁文件中已有相同版本、校验和和来源。没有升级 Tauri、React 或 SQLite。

| 直接引用 | 本地锁定版本和许可 | 用途与边界 |
| --- | --- | --- |
| crc32fast | 1.5.5，MIT 或 Apache-2.0 | 固定部件 ZIP32 校验值。仅生成新 DOCX、EPUB，拒绝异常内部路径和重复部件，不提供文件解压入口。 |
| webview2-com | 0.39.1，MIT，仅 Windows | 通过现有 [WebView2 打印到 PDF 流](https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/print) 处理离线、转义的阅读稿。使用独立隐藏窗口，限制页面导航、外部资源和输出时限。缺少相应运行时能力时提示失败。 |

应用使用原生选择器持有的目录令牌，无前端任意路径写入接口。目录链和原件在 Windows 本地 NTFS 上核对。预览后更改文件内容会使原替换确认失效。替换原件会生成可恢复的 .bak 副本。详见 [导出说明](EXPORT.md)。

## 第三批版本历史

P0-06-VERSION-HISTORY 沿用前两批 Tauri 2、Rust、React、pnpm 锁定版本和 Development 身份。仍使用项目级 SQLite 004 及 001–004 原始字节。`revision_subjects` 继续只服务 Revision，正文仍是文档所拥有的独立块。没有 DDL 改动、隐式建表、降级脚本或额外模型依赖。

本批读取前两批的操作收据和正文增量，不在打开时补写历史。结构变更新增不可变收据摘要，覆盖正反操作和涉及的正文块。第一次和第二次交付中已有的记录不会被改写。旧记录没有新增的结构摘要，按原格式和能够核实的历史证据读取。

建议用本批程序持续写入。第二批程序无法处理版本和待恢复草稿。即使能够读取一份干净的分章项目，也不应在两个版本之间交替编辑。第一批程序对分节项目的限制不变。请在回退前处理待恢复稿、确认完整保存、退出并保留完整目录及绑定。详见 [历史设计及试用边界](VERSION_HISTORY.md)。

## 第二批章节管理

P0-06-CHAPTERS 沿用首批锁定的工具链、库版本、Development 身份和 SQLite schema 004。分节由既有 DocumentSection 与 DocumentItem 表达，无新 SQL 迁移。参见 [分章与回退](CHAPTERS.md)。第一批的单体 `document.save` 收据摘要保持不变，分章后不再允许以旧的整稿请求覆盖章节。新写入按文档版本和章节条目 ID 核对。浏览器只额外记住已选作品和章节的 ID。

## 第一批写作

2026-12-12 · P0-06-DESKTOP-WRITING · Development · Windows x64

桌面壳沿用 [FND-005](../../docs/development/audits/2026-11-15-tauri-dependency-audit.md) 与 [Tauri 探针](../../spikes/tauri-windows/src-tauri/Cargo.lock) 已审计的 Rust 1.100.0、Tauri 2.12.5、tauri-build 2.7.4、@tauri-apps/api 2.12.4。前端 React 19.3.1、Vite 8.3.8、TypeScript 7.0.2、Vitest 5.1.0 和 Playwright 1.65.1 沿用 [T04 前端审计](../../docs/development/audits/t04-frontend-probe/README.md)。本机 Node 22.19.0、pnpm 11.7.0、VS 2022、Windows SDK、WebView2，构建与试用仅用 Development。

## 组合依赖

直接将原 Runner 清单作为桌面依赖时，Cargo 离线解析报告 serde_with 3.24.0 需要 serde_json >= 1.0.151，Runner 独立清单固定 1.0.149。两边的锁文件分别固定 serde 1.0.229 与 1.0.228。

桌面组合用 [单独的构建清单](src-tauri/runner/Cargo.toml) 指向同一份 Runner 库源码。沿用 Tauri 已审计锁文件内的 serde 1.0.229 和 serde_json 1.0.154，其余直接依赖按原 Runner 固定。原清单、原锁文件、数据库脚本与校验值不变。桌面版不启用 staging-host、production-host、command-preview、d09-preview。桌面测试须覆盖真实迁移、新建和重开、文本完整性与收据重放，不能把独立 Runner 的结果当作组合验证。

独立主程序无需安装器，不签发安装凭据，不承诺打开正式包。

## 与原型、存储的边界

写作区沿用本地 P0-06 原型 `c08454e` 的拆分、合并和投影算法，仅保留作品列表、正文、属性、对照阅读四种区域。入口沿用同一原型的原创渡口图。资源和布局代码均在本目录，构建无需拉取原型分支。浏览器本地存储只放偏好和布局，正文由原生服务读写。

新建时使用原始 001 基线，运行迁移 002–004，并核对 Development 标识、版本和完整性。每部作品关联独立正文文档。保存以预期版本和命令 ID 防止覆盖，将正文、版本、编辑操作和收据放在同一事务内。重放旧收据时还会核对当前磁盘上的版本和正文。已有库的打开路径只接受当前开发版格式、原始绑定和 schema 4，拒绝自动升级和未处理的日志。

若上次提交结果不明，且作者已撤销或改写当时的输入，桌面服务只读核对同一快照里的收据、正文与版本。没有收据且磁盘仍为原稿时只处理最新草稿，已有收据时从已提交版本继续。若两者都对不上，停止写入并保留窗口。相同输入的重试仍复用原命令 ID。

未修改共享 SQL、Runner 或主干上的环境配置。撤回应用代码时保留项目文件、备份、日志和本机登记，避免旧工具尝试打开、迁移或降级项目。初始化中断时保留现场，另选新的空目录试用。当前能力不包含注销登记、重绑定、跨机迁移或通用恢复。
