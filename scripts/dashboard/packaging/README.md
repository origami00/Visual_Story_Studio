# Dashboard Staging 云端打包

工作流 `Dashboard Staging Package Windows` 产出 Windows x64 Staging 安装候选。打包 PR 的工作流从该 PR 的 `main` 基线 SHA 构建应用，从 PR head 执行打包与验收脚本。工作流从 `main` 手动运行时，应用和打包器使用同一个触发提交。GitHub Actions 产物保留 14 天，按私有仓库权限访问。

- `VSS-Dashboard-Staging-<运行时 SHA 前八位>-Setup.exe` 使用当前用户的安装目录和开始菜单入口。
- `staging-package.json` 记录应用提交、打包器提交、MakeNSIS 版本、安装器和七个安装文件的 SHA-256。
- `staging-install-smoke.json` 记录托管 Windows 非管理员账户的首次安装、重复安装、已绑定项目和快捷方式保留、卸载后数据保留等验收结果。覆盖范围为同一安装包的重复安装。

安装目录为 `%LOCALAPPDATA%\Programs\VSS Dashboard Staging`。启动需要 PowerShell 7。已有安装在原位置重复安装时保留已存在的快捷方式。验证后使用仓库的 Staging 项目登记命令绑定项目。 [Dashboard 启动与登记说明](../../../dashboard/service/README.md)

本机打包使用与输入提交对应的现有 Release 二进制和网页构建，输出路径使用独立新目录。云端工作流从固定源码构建这些输入。编译器版本沿用现有实装验收所用的 MakeNSIS 3.13，托管环境从官方发行归档核对 SHA-256 后解压。 [NSIS 3.13 归档与 SHA-256](https://sourceforge.net/projects/nsis/files/NSIS%203/3.13/nsis-3.13.zip/download)

验收候选的正式升级与发布沿用项目所有者验收和 GitHub 发布流程。
