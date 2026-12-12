# P0-06 工作空间交互原型

以合成项目「纸月」验证 UI-01 和 UI-02 中的界面行为。复用 T04 已审计的 React、TypeScript、Vite、Vitest 和 Playwright 锁文件。工具链采用 Node 22.19.0、pnpm 11.7.0 与系统已有的 Edge。 [前端 UI 增量规范 V0.2](https://chatgpt.com/space/page_c44d65c8307881919e38c62c90541459) · [UI-01 提案](https://github.com/origami00/Visual_Story_Studio/pull/69) · [T04 审计](../../audits/t04-frontend-probe/README.md)

## 启动与验证

在本目录安装依赖并运行验证。

```powershell
pnpm install --frozen-lockfile --registry=https://registry.npmjs.org
pnpm typecheck
pnpm test
pnpm build
pnpm browser
pnpm dev
```

`pnpm dev` 在 IPv4 回环地址开放预览。浏览器用例在动态回环端口读取已构建产物，运行结束时关闭本次启动的服务器和浏览器。

2026-12-02，本机从已有缓存完成锁文件冻结安装。对官方 npm registry 执行 `pnpm audit --json` 返回 0 条通告。T04 历史记录所列 GHSA-fc5q-39xc-vjpf 已撤回。 [通告状态](https://github.com/advisories/GHSA-fc5q-39xc-vjpf)

## 原型边界

原型在浏览器内存中演示全局和项目工作空间、正文与角色、主题和密度、专注写作、模板副本和模拟副屏。草稿保全由同一页面会话中的取消、失败和切换场景验证。真实 Windows 输入法、原生窗口、跨屏 DPI、崩溃恢复、项目数据库与发布验收由对应阶段验证。
