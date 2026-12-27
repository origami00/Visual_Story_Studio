#Requires -Version 5.1
<#
.SYNOPSIS
Verifies the official v0.1.0 Windows x64 ZIP locally, then runs its UIA smoke.
.DESCRIPTION
Keep this file, release-smoke.ps1 and the official ZIP in the same directory.
Uses the fixed published SHA-256 and four-file MSVC layout. No network requests,
downloads, source checkout, Node, administrator access or real projects are used.
Requires an interactive 64-bit Windows desktop with WebView2 Runtime installed.
.PARAMETER ZipPath
Optional local ZIP path, including paths containing spaces. The fixed checksum
still applies to renamed files. The default is the official name next to this file.
.EXAMPLE
powershell.exe -NoProfile -NonInteractive -STA -File .\release-smoke-0.1.0.ps1
.EXAMPLE
powershell.exe -NoProfile -NonInteractive -STA -File .\release-smoke-0.1.0.ps1 -ZipPath 'D:\Downloads\release copy.zip'
#>
[CmdletBinding()]
param([string]$ZipPath = '')

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
$release010InputZip = $ZipPath
. (Join-Path $PSScriptRoot 'release-smoke.ps1')

function Get-SmokeRelease010 {
    # Code points keep Windows PowerShell 5.1 independent of source-file encoding.
    $suffix = -join @(@(0x5199,0x4f5c,0x5de5,0x4f5c,0x53f0) | ForEach-Object { [char]$_ })
    return [pscustomobject]@{
        FileName = 'Visual-Story-Studio-0.1.0-Windows-x64.zip'
        Sha256 = '876e22ed91ba385930bf30e0d6bc0421adc7aa904f25c257581b49501fcef8eb'
        Msvc = $true
        WindowTitle = 'Visual Story Studio ' + [char]0xb7 + ' ' + $suffix
    }
}
function Invoke-SmokeRelease010([string]$LocalZip = '') {
    $release = Get-SmokeRelease010
    if ([string]::IsNullOrWhiteSpace($LocalZip)) { $LocalZip = Join-Path $PSScriptRoot $release.FileName }
    Invoke-ReleaseSmoke $LocalZip $release.Sha256 $release.Msvc $release.WindowTitle
}

if ($MyInvocation.InvocationName -ne '.') {
    $output = @(Invoke-SmokeRelease010 $release010InputZip)
    if ($output.Count -gt 1) { $output[0..($output.Count-2)] | Write-Output }
    exit [int]$output[-1]
}
