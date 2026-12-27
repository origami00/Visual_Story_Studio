v0.1.0 Windows ZIP 本机验收
=========================

将 `release-smoke-0.1.0.ps1`、`release-smoke.ps1` 和已下载的
`Visual-Story-Studio-0.1.0-Windows-x64.zip` 放在同一文件夹。
无需源码、Node 或管理员权限。使用 Windows 10/11 x64 的交互桌面，
事先安装 Microsoft Edge WebView2 Runtime；脚本不下载或安装任何东西。

在该文件夹打开 **64 位 Windows PowerShell 5.1**，运行：

```powershell
powershell.exe -NoProfile -NonInteractive -STA -File .\release-smoke-0.1.0.ps1
```

ZIP 在其他位置或改名后可指定本机路径：

```powershell
powershell.exe -NoProfile -NonInteractive -STA -File .\release-smoke-0.1.0.ps1 -ZipPath 'D:\Downloads\release copy.zip'
```

入口固定使用已发布 MSVC 四文件布局及 SHA256
`876e22ed91ba385930bf30e0d6bc0421adc7aa904f25c257581b49501fcef8eb`，
不提供覆盖摘要、切换 GNU 或联网下载的参数。它会先核对 ZIP，才解压执行；
摘要或成员不符时不会启动应用。通用 `release-smoke.ps1` 仍可单独验证其他版本。

运行时不要操作测试窗口。应能看到“Visual Story Studio · 写作工作台”窗口：
先打开“本机项目中心”，确认 0 个项目后关闭；再打开新建项目空表单，
核对未选文件夹时“创建项目”禁用，取消返回，最后正常退出。
脚本用 UIA 操作真实控件，不发送全局快捷键；Ctrl N/O 只核对按钮显示标签。
不会选择文件夹、打开已有项目、创建项目或写入创作正文。

只有命令退出码为 0，且 JSON 中 `complete: true`、`stage: "PASSED"`，
才表示本次窗口、UIA 业务与正常退出检查通过。
结果保存在控制台提示的 `%TEMP%/vss-release-smoke-<UUID>/result.json`。
每次生成新的 `--exercise=<UUID>`，应用在自己的 `exercises/<UUID>` 下
建立独立登记与 WebView 配置，不读写既有项目登记。测试配置与解压文件保留，
脚本不扫描或清理其他用户目录。结果不含 UI 树、项目路径或原始异常。

若无交互桌面、窗口/业务控件不可见、标题不符、UIA 不可用或退出异常，
验收会失败。仅看见窗口不算通过；失败结果保留阶段与固定错误代码。
若系统执行策略阻止运行，按本机管理规定处理；脚本不更改执行策略。

当前开发验证包含 Linux PowerShell 7 的语法、合成包及入口分发测试。
这不能替代 Windows PowerShell 5.1 和真实 WebView2/UIA 的实机结果。
