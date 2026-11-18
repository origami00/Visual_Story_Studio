[CmdletBinding()]
param(
    [ValidateSet('Development', 'Staging', 'Production')]
    [string]$Environment = 'Development',

    [guid]$ProjectId,

    [switch]$VerifyOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$binary = Join-Path $repo 'dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe'
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
    throw 'The Windows release binary is missing. Build dashboard/service for x86_64-pc-windows-msvc.'
}

$launch = [System.Diagnostics.ProcessStartInfo]::new()
$launch.FileName = $binary
$launch.UseShellExecute = $false
$launch.CreateNoWindow = $true
$launch.RedirectStandardInput = $true
$launch.RedirectStandardOutput = $true
$launch.StandardInputEncoding = [System.Text.UTF8Encoding]::new($false)
$launch.StandardOutputEncoding = [System.Text.UTF8Encoding]::new($false)
$launch.WorkingDirectory = $repo
$launch.ArgumentList.Add($Environment.ToLowerInvariant())
if ($PSBoundParameters.ContainsKey('ProjectId')) {
    $launch.ArgumentList.Add($ProjectId.ToString('D'))
}

$process = [System.Diagnostics.Process]::new()
$process.StartInfo = $launch
$started = $false
try {
    if (-not $process.Start()) {
        throw 'The dashboard process did not start.'
    }
    $started = $true
    $temporary = [System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
    try {
        $process.StandardInput.WriteLine([Convert]::ToHexString($temporary).ToLowerInvariant())
        $process.StandardInput.Flush()
    } finally {
        [Array]::Clear($temporary, 0, $temporary.Length)
    }

    # Child readiness is emitted after a process-bound authenticated loopback check.
    $readiness = $process.StandardOutput.ReadLineAsync().WaitAsync([TimeSpan]::FromSeconds(15)).GetAwaiter().GetResult()
    if (-not $readiness) {
        throw 'Dashboard startup ended before verified readiness.'
    }
    $status = $readiness | ConvertFrom-Json
    $ports = @{ Development = 4310; Staging = 4311; Production = 4312 }
    if ($status.origin -ne "http://127.0.0.1:$($ports[$Environment])" -or
        $status.environment -ne $Environment.ToLowerInvariant()) {
        throw 'Dashboard readiness does not match the selected environment.'
    }
    [pscustomobject]@{
        Origin = $status.origin
        Environment = $status.environment
        Instance = $status.instance_id
        Project = $status.project_id
    }
    if (-not $VerifyOnly) {
        Write-Host 'Dashboard is running. Press Enter to stop it.'
        [void][Console]::ReadLine()
    }
} finally {
    if ($started) {
        if (-not $process.HasExited) {
            try {
                $process.StandardInput.WriteLine('stop')
            } catch [System.IO.IOException] {
                # The process may have exited after HasExited was checked.
            } finally {
                $process.StandardInput.Close()
            }
        }
        $exited = $process.WaitForExit(10000)
        $exitCode = if ($exited) { $process.ExitCode }
        $process.Dispose()
        if (-not $exited) {
            throw 'Dashboard did not finish shutdown within ten seconds.'
        }
        if ($exitCode -ne 0) {
            throw "Dashboard exited with code $exitCode."
        }
    } else {
        $process.Dispose()
    }
}
