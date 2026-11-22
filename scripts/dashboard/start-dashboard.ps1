[CmdletBinding()]
param(
    [ValidateSet('Development', 'Staging', 'Production')]
    [string]$Environment = 'Development',

    [guid]$ProjectId,

    [switch]$VerifyOnly,

    [switch]$NoBrowser,

    [switch]$MeasureStartup
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if ($MeasureStartup -and (-not $VerifyOnly -or $NoBrowser)) {
    throw 'MeasureStartup requires VerifyOnly with Dashboard browser resources.'
}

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

$expectedProject = if ($PSBoundParameters.ContainsKey('ProjectId')) { $ProjectId.ToString('D') }
$serveBrowser = -not ($NoBrowser -or $VerifyOnly)
if ($serveBrowser -or $MeasureStartup) {
    $launch.ArgumentList.Add('--browser-resources')
    $launch.ArgumentList.Add((Join-Path $repo 'dashboard/web/dist'))
}

function Read-DashboardCommand {
    $line = [System.Text.StringBuilder]::new(13)
    $overflow = $false
    while ($true) {
        $key = [Console]::ReadKey($true)
        if ($key.Key -eq [ConsoleKey]::Enter) {
            if ($overflow) { return 'invalid' }
            return $line.ToString()
        }
        if ($key.Key -eq [ConsoleKey]::Backspace) {
            if ($line.Length -gt 0) { $line.Length-- }
        } elseif ($line.Length -lt 13) {
            [void]$line.Append($key.KeyChar)
        } else {
            $overflow = $true
        }
    }
}

$process = [System.Diagnostics.Process]::new()
$process.StartInfo = $launch
$started = $false
try {
    if ($MeasureStartup) { $launchStartedAt = [Diagnostics.Stopwatch]::GetTimestamp() }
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
    if ($MeasureStartup) {
        $startupMilliseconds = [Math]::Round([Diagnostics.Stopwatch]::GetElapsedTime($launchStartedAt).TotalMilliseconds, 1)
    }
    if (-not $readiness) {
        throw 'Dashboard startup ended before verified readiness.'
    }
    $status = $readiness | ConvertFrom-Json
    $ports = @{ Development = 4310; Staging = 4311; Production = 4312 }
    if ($status.origin -cne "http://127.0.0.1:$($ports[$Environment])" -or
        $status.environment -cne $Environment.ToLowerInvariant() -or
        $status.project_id -cne $expectedProject) {
        throw 'Dashboard readiness does not match the selected origin, environment and project.'
    }
    $result = [ordered]@{
        Origin = $status.origin
        Environment = $status.environment
        Instance = $status.instance_id
        Project = $status.project_id
    }
    if ($MeasureStartup) { $result.StartupMilliseconds = $startupMilliseconds }
    [pscustomobject]$result
    if ($serveBrowser) {
        Write-Host "Open $($status.origin) in the browser."
        Write-Host 'Compare the browser code, then type pair CODE and press Enter. Input is hidden. Press Enter on a blank line or type stop to exit.'
        while (-not $process.HasExited) {
            $command = Read-DashboardCommand
            if ($command -ceq 'stop' -or $command -ceq '') { break }
            if ($command -cnotmatch '\Apair [0-9A-F]{8}\z') {
                Write-Host 'Invalid command. Enter pair followed by eight uppercase hexadecimal characters.'
                continue
            }
            $process.StandardInput.WriteLine($command)
            $process.StandardInput.Flush()
            $reply = $process.StandardOutput.ReadLineAsync().WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
            switch -CaseSensitive ($reply) {
                'VSS_PAIR_ACCEPTED' { Write-Host 'Pairing accepted.' }
                'VSS_PAIR_REJECTED' { Write-Host 'Pairing rejected or expired. Check the code shown in the browser.' }
                default { throw 'Dashboard returned an unexpected control response.' }
            }
        }
    } elseif (-not $VerifyOnly) {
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
