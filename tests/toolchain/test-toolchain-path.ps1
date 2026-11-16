#Requires -Version 5.1
$ErrorActionPreference = 'Stop'
$initializer = Join-Path $PSScriptRoot '../../scripts/toolchain/Initialize-VssToolchain.ps1'
$rustBin = Join-Path $env:USERPROFILE '.cargo\bin'
$originalPath = $env:Path
$persistentBefore = [Environment]::GetEnvironmentVariable('Path', 'User')
try {
    $env:Path = (@($env:Path -split ';' | Where-Object { $_.TrimEnd('\') -ine $rustBin.TrimEnd('\') }) -join ';')
    if (Get-Command rustc -ErrorAction SilentlyContinue) { throw 'Fixture cannot reproduce missing Rust PATH.' }
    if (-not (Test-Path -LiteralPath $initializer)) { throw 'RED: toolchain initializer is not implemented.' }
    $result = . $initializer
    if (-not $result.rust_commands_resolved) { throw 'Rust commands still unresolved.' }
    $pathOnce = $env:Path
    $null = . $initializer
    if ($env:Path -cne $pathOnce) { throw 'Initialization is not idempotent.' }
    if ([Environment]::GetEnvironmentVariable('Path', 'User') -cne $persistentBefore) { throw 'Persistent User PATH was changed.' }
    foreach ($tool in @('rustup','rustc','cargo')) {
        $command = Get-Command $tool -CommandType Application
        if ($command.Source -ine (Join-Path $rustBin ($tool+'.exe'))) { throw ('Unexpected Rust executable: '+$tool) }
    }
    $child = '$ErrorActionPreference="Stop"; foreach($t in @("rustup","rustc","cargo")){ & $t --version; if($LASTEXITCODE -ne 0){exit $LASTEXITCODE} }; exit 0'
    $encodedChild = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($child))
    powershell.exe -NoProfile -NonInteractive -EncodedCommand $encodedChild
    if ($LASTEXITCODE -ne 0) { throw 'Fresh initialized child could not invoke Rust.' }
    Write-Output 'PASS: stale PATH repaired for current process and fresh child; idempotent; persistent PATH unchanged.'
} finally { $env:Path = $originalPath }
