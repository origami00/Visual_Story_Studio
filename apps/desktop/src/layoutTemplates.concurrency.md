# 第 20 批 P1-08 / UI-AT-14 Device 并发保存

状态：review；VSS C02/D02。起点 `1741b3d4959605b6ba5b24acedaeee76dd5430b7`，独立分支 `codex/vss-layout-concurrency-cloud-20261213`。仅改 layoutTemplates 与 commandSettings 保存函数、专属测试和本说明；没有修改 Desk/Writing/Manuscript、workspaceWindows、ProjectLayouts、main、SQL 或依赖。无推送、PR、Actions。

## 实际问题与修复契约

原布局服务已经克隆待保存布局并使用 Web Lock，但锁内才读取可变 `this.raw/revision`。同一 LayoutStore 的两个旧快照若排队等待另一页面释放锁，前一个提交会推进实例内部版本；后一个因此把旧整体数据“升级”为最新基线，两次均成功，前一个新模板丢失。

修复只在调用入口复制基线 raw / legacy raw / revision。锁内比较、版本推进及辅助窗口失败回退均采用该调用自己的基线；不会因同一实例的另一调用成功而自动重基。第二个旧写入明确冲突，不写新配置、不开始窗口恢复，也不替换已保存原串。用户重新读取后再追加可保留两方模板。

命令映射原本具有跨页 CAS 和外部更改通知，但把调用方 Snapshot 和 Settings 的可变引用留到取锁后才使用。现在调用时固定 raw/revision，并同步校验、复制命令键和列表。锁等待期间修改原对象不能更换已核对内容，也不能通过改写 base 对象将旧草稿默默授权为新版本。现有默认命令、语法白名单、canonical v1 字节校验、只读未来版本、Web Lock、读回验证和 UI 显式重读保持。

不自动合并整棵布局或整份命令配置。冲突时保留调用方草稿；在新基线上明确保存后才持久化。UI-AT-13 意图、原字符串回退和保全记录流程未改动。

## 两页红绿证据

`tests/layout-concurrency.mjs` 使用两个真实 Chromium 页面、共享 WebStorage/Web Locks、真实 LayoutStore、窗口模板弹窗和命令设置组件。

- 原 `1741b3d`：乙页持布局锁，甲页排队两份旧快照；结果 `[fulfilled, fulfilled]`，存储配置仅剩“排队乙”。脚本在丢写断言失败，日志保留 `UI_AT14_QUEUE` 结果。
- 修复后：同场景结果 `[fulfilled, rejected]`，保留“排队甲”，修订只推进一次。
- 乙页的旧窗口模板保存被拒绝，名称草稿保留；新的读取页面可追加同一项目的窗口模板，旧模板保持且不实际恢复辅助窗口。
- 两页同时编辑命令映射：首个保存后，另页保留其未保存快捷键并提示外部更改、禁用旧保存；用户确认重读后追加自己的映射。第四页重开同时读到两方模板和两份映射；核对活动草稿不变后，再关闭合成测试浏览器并以同一临时 profile 重启，两个存储记录保持。
- 两个活动页面的未保存正文和编辑器 DOM 实例保持不变。

## 实际验证

- `pnpm --dir apps/desktop typecheck`：通过。
- `pnpm --dir apps/desktop exec vitest run src/layoutTemplates.concurrent.test.ts src/commandSettings/concurrency.test.ts src/layoutTemplates.test.ts src/layoutRecovery.test.ts src/commandSettings/registry.test.ts`：5 文件、27 项通过，其中新增 3 项并发用例；命令外部写入夹具先验证为合法 canonical 快照，避免损坏夹具造成假阳性。
- `CHROMIUM_PATH=/usr/bin/chromium node apps/desktop/tests/layout-concurrency.mjs`：原基线红、修复后绿，完成上述两页、新页面及完整 Chromium profile 重开流程。
- `node apps/desktop/tests/layout-recovery.mjs`（CHROMIUM_PATH）：通过，写前中断、原串保全、确认恢复、未来版本与当前稿件保护回归。
- `node apps/desktop/tests/layout-templates.mjs`（PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH）：通过，原布局拖拽、任务模板、编辑器保持与损坏回退回归。
- `pnpm --dir apps/desktop build`、`git diff --check`：通过。构建仍有主包大于 500 kB 提示，不在本批扩大拆包范围。

只改前端配置服务，不重复运行 Rust/Windows 全量。全部为合成资料。Linux Chromium 结果不替代真实 Windows WebView/Web Locks、IME、原生窗口恢复或掉电持久性。

## 调用接口意见

本补丁确保“调用之后排队等待”的基线不可漂移。若调用者在旧 UI payload 形成后，等另一保存已完成才首次调用 write，服务仅凭新传入的整体值无法判断那是主动替换还是晚到旧意图。要区分该情况，调用者必须随草稿传入创建时的显式预期 revision/raw，并在异步步骤后检查上下文；不能在保存瞬间重新取最新版本冒充草稿基线。

当前实际两页模板和命令界面的 pending/dirty/外部更改保护均通过，未复现其之外的晚到 UI payload，因此本批不合入 ce54f6f、不触碰 Desk 的联动视图护栏。若后续出现明确 UI 触发路径，应从主控确认的新基线用单独提交接入这一显式令牌，保持编辑器联动不变。
