# Read-only Windows prerequisite inventory. Does not install tools or change PATH.
# Exit 2 means one or more core commands are absent from the inherited PATH.
# Exit 0 means the inventory completed, NOT that Tauri or FND-005 is accepted.
$ErrorActionPreference = 'Stop'
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$toolResults = @()
foreach ($name in @('git', 'node', 'pnpm', 'rustup', 'rustc', 'cargo')) {
    $resolved = Get-Command $name -ErrorAction SilentlyContinue | Select-Object -First 1
    $result = [ordered]@{ name = $name; resolved = ($null -ne $resolved); path = $null; version = $null; exit_code = $null }
    if ($null -ne $resolved) {
        $result.path = $resolved.Source
        # rustup prints informational version text on stderr; PS 5.1 must not
        # interpret that stream alone as a failed command. Keep the real exit.
        $ErrorActionPreference = 'Continue'
        $result.version = (@(& $resolved.Source --version 2>&1) | ForEach-Object { "$_" }) -join "`n"
        $result.exit_code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
    }
    $toolResults += [pscustomobject]$result
}
$visualStudio = @()
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path -LiteralPath $vswhere) {
    foreach ($component in @('Microsoft.VisualStudio.Workload.NativeDesktop', 'Microsoft.VisualStudio.Workload.VCTools', 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64', 'Microsoft.VisualStudio.Component.Windows11SDK.26100')) {
        $matches = @(& $vswhere -all -products '*' -requires $component -property installationPath)
        $visualStudio += [pscustomobject]@{ component = $component; installations = $matches; exit_code = $LASTEXITCODE }
    }
}
$sdkResults = @()
$kitsKey = Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows Kits\Installed Roots' -ErrorAction SilentlyContinue
if ($null -ne $kitsKey -and $kitsKey.KitsRoot10) {
    $includePath = Join-Path $kitsKey.KitsRoot10 'Include'
    if (Test-Path -LiteralPath $includePath) {
        foreach ($version in Get-ChildItem -LiteralPath $includePath -Directory) {
            $sdkResults += [pscustomobject]@{
                version = $version.Name
                windows_h = Test-Path -LiteralPath (Join-Path $version.FullName 'um\Windows.h')
                kernel32_x64 = Test-Path -LiteralPath (Join-Path $kitsKey.KitsRoot10 ('Lib\' + $version.Name + '\um\x64\kernel32.lib'))
            }
        }
    }
}
$webViewResults = @()
foreach ($key in @('HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}')) {
    $value = Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue
    if ($null -ne $value) { $webViewResults += [pscustomobject]@{ registry_key = $key; version = $value.pv } }
}
$missing = @($toolResults | Where-Object { -not $_.resolved -or $_.exit_code -ne 0 })
[ordered]@{
    schema_version = 1
    observed_at = [DateTimeOffset]::UtcNow.ToString('o')
    powershell_version = $PSVersionTable.PSVersion.ToString()
    process_path_has_cargo = (@($env:Path -split ';') -contains $cargoBin)
    user_path_has_cargo = (@([Environment]::GetEnvironmentVariable('Path', 'User') -split ';') -contains $cargoBin)
    tools = $toolResults
    visual_studio = $visualStudio
    windows_sdk = $sdkResults
    webview2 = $webViewResults
    tauri_build_executed = $false
    tauri_launch_executed = $false
    unresolved_core_commands = @($missing | ForEach-Object { $_.name })
} | ConvertTo-Json -Depth 6
if ($missing.Count -gt 0) { exit 2 }
exit 0
