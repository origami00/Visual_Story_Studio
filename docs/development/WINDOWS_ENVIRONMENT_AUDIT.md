# Windows Local Environment Audit

**Status:** Not yet executed  
**Target:** Windows x64, native toolchain, no Docker.

## Required checks

Run from PowerShell and record the complete output and version numbers.

```powershell
$ErrorActionPreference = "Continue"
Write-Host "=== OS ==="
Get-ComputerInfo | Select-Object WindowsProductName, WindowsVersion, OsBuildNumber
Write-Host "=== Git ==="
git --version
Write-Host "=== Codex ==="
codex --version
Write-Host "=== Node ==="
node --version
npm --version
Write-Host "=== pnpm ==="
pnpm --version
Write-Host "=== Rust ==="
rustc --version
cargo --version
rustup show
Write-Host "=== Tauri CLI ==="
cargo tauri --version
Write-Host "=== C++ Build Tools ==="
where.exe cl
Write-Host "=== WebView2 ==="
Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\*" -ErrorAction SilentlyContinue |
  Select-Object name, pv
Write-Host "=== SQLite CLI (optional) ==="
sqlite3 --version
```

## Interpretation

- Missing tools are reported as missing; do not silently install or alter PATH.
- SQLite CLI is optional; Rust SQLite libraries may be used by the application.
- Tauri CLI may not be installed yet because the repository has no Tauri project. Record this as pending rather than a failure.
- C++ Build Tools and WebView2 requirements must be confirmed against the selected Tauri version.
- Do not install Docker or WSL as a prerequisite.
- Do not run commands against real creative project databases.

## Result template

| Tool | Detected version | Required version | Status | Notes |
|---|---|---|---|---|
| Windows | TBD | x64 supported Windows | pending | |
| Git | TBD | TBD | pending | |
| Codex | TBD | current supported client | pending | |
| Node.js | TBD | selected LTS | pending | |
| pnpm | TBD | pinned by project | pending | |
| Rust | TBD | pinned toolchain | pending | |
| MSVC Build Tools | TBD | compatible toolchain | pending | |
| WebView2 | TBD | supported runtime | pending | |
