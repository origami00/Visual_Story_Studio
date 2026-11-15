#Requires -Version 5.1
[CmdletBinding()]
param(
    [ValidateSet('Debug', 'Release')]
    [string]$Configuration = 'Debug',
    [switch]$LaunchOnly,
    [ValidateRange(5, 180)]
    [int]$StartupTimeoutSeconds = 120
)

$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$spike = Join-Path $PSScriptRoot '..\..\spikes\tauri-windows'
$profile = $Configuration.ToLowerInvariant()
$exe = Join-Path $spike "src-tauri\target\$target\$profile\vss-fnd005-tauri-spike.exe"

if (-not $LaunchOnly) {
    $originalPath = $env:Path
    $originalJobs = $env:CARGO_BUILD_JOBS
    $originalTargetDir = $env:CARGO_TARGET_DIR
    Push-Location -LiteralPath $spike
    try {
        . "$PSScriptRoot\Initialize-VssToolchain.ps1" | Out-Null
        $env:CARGO_BUILD_JOBS = if ($Configuration -eq 'Debug') { '3' } else { '2' }
        $env:CARGO_TARGET_DIR = Join-Path (Get-Location).Path 'src-tauri\target'
        pnpm install --frozen-lockfile
        if ($LASTEXITCODE -ne 0) { throw "pnpm install failed (exit $LASTEXITCODE)." }
        $tauriArgs = @('build', '--no-bundle', '--target', $target)
        if ($Configuration -eq 'Debug') { $tauriArgs += '--debug' }
        $buildTime = [Diagnostics.Stopwatch]::StartNew()
        # The direct CLI shim preserves Cargo's argument separator.
        & ./node_modules/.bin/tauri.CMD @tauriArgs -- --locked
        if ($LASTEXITCODE -ne 0) { throw "Tauri build failed (exit $LASTEXITCODE)." }
        $buildTime.Stop()
        $pdb = @(
            [IO.Path]::ChangeExtension($exe, 'pdb')
            (Join-Path (Split-Path $exe) 'vss_fnd005_tauri_spike.pdb')
        ) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
        [pscustomobject]@{
            configuration = $Configuration
            exit_code = 0
            elapsed = $buildTime.Elapsed.ToString()
            executable = (Get-Item -LiteralPath $exe).FullName
            sha256 = (Get-FileHash -LiteralPath $exe).Hash
            pdb = if ($pdb) { (Get-Item -LiteralPath $pdb).FullName }
        }
    }
    finally {
        Pop-Location
        $env:Path = $originalPath
        $env:CARGO_BUILD_JOBS = $originalJobs
        $env:CARGO_TARGET_DIR = $originalTargetDir
    }
    return
}

$exe = (Get-Item -LiteralPath $exe).FullName
$executableHash = (Get-FileHash -LiteralPath $exe).Hash
$run = Join-Path ([IO.Path]::GetTempPath()) ('vss-fnd005-tauri-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $run | Out-Null
$evidence = Join-Path $run 'frontend-rust-reply.txt'
$originalRunDir = $env:VSS_FND005_RUN_DIR
$originalWebViewDir = $env:WEBVIEW2_USER_DATA_FOLDER
$startupTime = [Diagnostics.Stopwatch]::StartNew()
try {
    $env:VSS_FND005_RUN_DIR = $run
    $env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $run 'webview'
    $app = Start-Process -FilePath $exe -WorkingDirectory $run -WindowStyle Hidden -PassThru
}
finally {
    $env:VSS_FND005_RUN_DIR = $originalRunDir
    $env:WEBVIEW2_USER_DATA_FOLDER = $originalWebViewDir
}
$expected = 'Rust replied: FND-005 ping OK (PID {0})' -f $app.Id
try {
    while ($startupTime.Elapsed.TotalSeconds -lt $StartupTimeoutSeconds) {
        $app.Refresh()
        if ($app.HasExited) { throw "Spike exited before reporting the React reply (exit $($app.ExitCode)). Evidence directory: $run" }
        if (Test-Path -LiteralPath $evidence -PathType Leaf) {
            $reply = Get-Content -LiteralPath $evidence -Raw
            if ($reply -and $reply.TrimEnd() -ceq $expected) {
                [pscustomobject]@{
                    executable = $exe
                    sha256 = $executableHash
                    process_id = $app.Id
                    elapsed = $startupTime.Elapsed.ToString()
                    run_directory = $run
                    webview_profile = Join-Path $run 'webview'
                    evidence = $evidence
                    reply = $expected
                }
                return
            }
        }
        Start-Sleep -Milliseconds 250
    }
    throw "Spike did not report the expected React reply within $StartupTimeoutSeconds seconds. Evidence directory: $run"
}
catch {
    if (-not $app.HasExited) { $app.Kill() }
    throw
}
