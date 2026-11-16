#Requires -Version 7.0
# Requires PowerShell 7. Creates only an isolated synthetic temporary fixture.
[CmdletBinding()]
param(
    [ValidateRange(1,900)][int]$TimeoutSeconds = 180,
    [string[]]$ExtraRustcArguments = @(),
    [string]$TemporaryRoot = [IO.Path]::GetTempPath(),
    [switch]$Cargo,
    [hashtable]$ChildEnvironment = @{}
)
$ErrorActionPreference = 'Stop'
$root = Join-Path $TemporaryRoot ('vss-rust-debug-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$source = Join-Path $root 'smoke.rs'
Set-Content -LiteralPath $source -Encoding utf8 'fn main() { println!("VSS_FND005_RUST_SMOKE_OK"); }'
$exe = Join-Path $root 'smoke.exe'
$pdb = Join-Path $root 'smoke.pdb'
$tool = Join-Path $env:USERPROFILE '.cargo/bin/rustc.exe'
$arguments = @('--target','x86_64-pc-windows-msvc',$source,'-o',$exe) + $ExtraRustcArguments
if ($Cargo) {
    Set-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Encoding utf8 "[package]`nname = `"vss_debug_smoke`"`nversion = `"0.0.0`"`nedition = `"2021`"`n[[bin]]`nname = `"smoke`"`npath = `"smoke.rs`""
    $tool = Join-Path $env:USERPROFILE '.cargo/bin/cargo.exe'
    $arguments = @('build','--offline','--verbose','--target','x86_64-pc-windows-msvc')
    $exe = Join-Path $root 'target/x86_64-pc-windows-msvc/debug/smoke.exe'
    $pdb = Join-Path $root 'target/x86_64-pc-windows-msvc/debug/smoke.pdb'
}
$psi = [Diagnostics.ProcessStartInfo]::new($tool)
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$psi.WindowStyle = 'Hidden'
$psi.WorkingDirectory = $root
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
foreach ($arg in $arguments) { $psi.ArgumentList.Add($arg) }
foreach ($key in $ChildEnvironment.Keys) { $psi.Environment[$key] = $ChildEnvironment[$key] }
$p = [Diagnostics.Process]::new()
$p.StartInfo = $psi
$started = [DateTimeOffset]::UtcNow
$watch = [Diagnostics.Stopwatch]::StartNew()
[void]$p.Start()
$outTask = $p.StandardOutput.ReadToEndAsync()
$errTask = $p.StandardError.ReadToEndAsync()
$owned = @{$p.Id = $p.StartTime}
$samples = [Collections.Generic.List[object]]::new()
while (-not $p.WaitForExit(250)) {
    # Query only children of verified task processes; never enumerate/kill global PDB servers.
    foreach ($parentId in @($owned.Keys)) {
        $parent = Get-Process -Id $parentId -ErrorAction SilentlyContinue
        if (-not $parent -or $parent.StartTime -ne $owned[$parentId]) { continue }
        $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $parentId")
        $parentAfterQuery = Get-Process -Id $parentId -ErrorAction SilentlyContinue
        if (-not $parentAfterQuery -or $parentAfterQuery.StartTime -ne $owned[$parentId]) { continue }
        foreach ($child in $children) {
            if ($child.CreationDate -ge $owned[$parentId]) {
                $liveChild = Get-Process -Id $child.ProcessId -ErrorAction SilentlyContinue
                if ($liveChild -and [math]::Abs(($liveChild.StartTime - $child.CreationDate).TotalMilliseconds) -lt 1) {
                    $owned[[int]$child.ProcessId] = $liveChild.StartTime
                }
            }
        }
    }
    foreach ($processId in @($owned.Keys)) {
        $proc = Get-Process -Id $processId -ErrorAction SilentlyContinue
        if ($proc -and $proc.StartTime -eq $owned[$processId]) {
            $samples.Add([ordered]@{seconds=[math]::Round($watch.Elapsed.TotalSeconds,2);pid=$processId;name=$proc.ProcessName;cpu=$proc.CPU;path=$proc.Path})
        }
    }
    if ($watch.Elapsed.TotalSeconds -ge $TimeoutSeconds) { break }
}
$timedOut = -not $p.HasExited
if ($timedOut) {
    # Kill only verified rustc/cargo/link processes. A PDB service may be shared: never kill it.
    foreach ($processId in @($owned.Keys)) {
        $proc = Get-Process -Id $processId -ErrorAction SilentlyContinue
        if ($proc -and $proc.StartTime -eq $owned[$processId] -and $proc.ProcessName -in @('rustc','cargo','link')) { $proc.Kill() }
    }
    [void]$p.WaitForExit(10000)
}
$watch.Stop()
$compileExited = $p.HasExited
$compileExit = if ($compileExited) { $p.ExitCode } else { $null }
$streamsComplete = $outTask.Wait(5000) -and $errTask.Wait(5000)
if ($streamsComplete) {
    Set-Content (Join-Path $root 'stdout.log') $outTask.GetAwaiter().GetResult()
    Set-Content (Join-Path $root 'stderr.log') $errTask.GetAwaiter().GetResult()
} else {
    # A descendant may retain inherited pipe handles; do not wait indefinitely.
    Set-Content (Join-Path $root 'stderr.log') 'Output capture deadline exceeded; inspect verified task processes.'
}
$runOutput = $null
$runExit = $null
$runSeconds = $null
$runTimedOut = $false
if ($compileExited -and -not $timedOut -and $compileExit -eq 0 -and (Test-Path $exe)) {
    $runPsi = [Diagnostics.ProcessStartInfo]::new($exe)
    $runPsi.UseShellExecute = $false
    $runPsi.CreateNoWindow = $true
    $runPsi.RedirectStandardOutput = $true
    $runPsi.RedirectStandardError = $true
    $run = [Diagnostics.Process]::new()
    $run.StartInfo = $runPsi
    $runWatch = [Diagnostics.Stopwatch]::StartNew()
    [void]$run.Start()
    $runOut = $run.StandardOutput.ReadToEndAsync()
    $runErr = $run.StandardError.ReadToEndAsync()
    $runTimedOut = -not $run.WaitForExit(60000)
    if ($runTimedOut) { $run.Kill(); $run.WaitForExit() }
    $runWatch.Stop()
    $runSeconds = $runWatch.Elapsed.TotalSeconds
    $runOutput = $runOut.GetAwaiter().GetResult().Trim()
    Set-Content (Join-Path $root 'run-stderr.log') $runErr.GetAwaiter().GetResult()
    $runExit = $run.ExitCode
}
$pass = $compileExited -and $streamsComplete -and -not $runTimedOut -and -not $timedOut -and $compileExit -eq 0 -and (Test-Path $pdb) -and (Get-Item $pdb).Length -gt 0 -and $runExit -eq 0 -and $runOutput -eq 'VSS_FND005_RUST_SMOKE_OK'
$result = [ordered]@{passed=$pass;diagnostic_overrides=($ExtraRustcArguments.Count -gt 0 -or $ChildEnvironment.Count -gt 0);started=$started.ToString('o');seconds=$watch.Elapsed.TotalSeconds;timed_out=$timedOut;exited=$compileExited;log_capture_complete=$streamsComplete;exit_code=$compileExit;tool=$tool;arguments=$arguments;output_root=$root;pdb_exists=(Test-Path $pdb);run_seconds=$runSeconds;run_timed_out=$runTimedOut;run_exit=$runExit;run_output=$runOutput;process_samples=$samples}
$result | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $root 'result.json')
$result | ConvertTo-Json -Depth 8
if (-not $pass) { exit 1 }
