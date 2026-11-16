#Requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Z][A-Z0-9]*-[0-9]+(-[A-Z0-9]+)*$')][string]$TaskId,
    [Parameter(Mandatory)][ValidatePattern('^[A-Z][0-9]{2}$')][string]$RoleId,
    [Parameter(Mandatory)][guid]$SessionId,
    [Parameter(Mandatory)][string]$RepositoryPath,
    [string]$OutputPath,
    [string]$DeclaredSummary
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($SessionId -eq [guid]::Empty) { throw 'SessionId must be nonempty.' }
$repo = (Get-Item -LiteralPath $RepositoryPath).FullName
if (-not [IO.Directory]::Exists($repo)) { throw 'RepositoryPath must be a directory.' }
$git = (Get-Command git -CommandType Application | Select-Object -First 1).Source
$evidence = [Collections.Generic.List[object]]::new()
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$comparison = if ($IsWindows) { [StringComparison]::OrdinalIgnoreCase } else { [StringComparison]::Ordinal }

function Invoke-GitRead([string[]]$Arguments, [string[]]$Overrides = @()) {
    $info = [Diagnostics.ProcessStartInfo]::new($git)
    $info.WorkingDirectory = $repo
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = $utf8
    $info.StandardErrorEncoding = [Text.Encoding]::UTF8
    foreach ($key in @($info.Environment.Keys)) {
        if ($key.StartsWith('GIT_', [StringComparison]::OrdinalIgnoreCase)) {
            [void]$info.Environment.Remove($key)
        }
    }
    $info.Environment['GIT_OPTIONAL_LOCKS'] = '0'
    $info.Environment['GIT_TERMINAL_PROMPT'] = '0'
    $info.Environment['GIT_NO_LAZY_FETCH'] = '1'
    $command = @('-c', 'core.fsmonitor=false') + $Overrides + $Arguments
    foreach ($arg in $command) { $info.ArgumentList.Add($arg) }
    $started = [DateTimeOffset]::UtcNow.ToString('o')
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        $value = $stdout.GetAwaiter().GetResult()
        [void]$stderr.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) {
            throw "Git command '$($Arguments[0])' failed (exit $($process.ExitCode)). No report was written."
        }
        $evidence.Add([ordered]@{
            kind = 'git_command'
            executable = 'git'
            arguments = $command
            startedUtc = $started
            endedUtc = [DateTimeOffset]::UtcNow.ToString('o')
            exitCode = $process.ExitCode
        })
        return $value
    } finally {
        $process.Dispose()
    }
}

function Split-GitRecords([AllowEmptyString()][string]$Text) {
    $Text.Split([char]0, [StringSplitOptions]::RemoveEmptyEntries)
}

function Check-OutputParent([IO.DirectoryInfo]$Directory, [string[]]$BlockedRoots) {
    for ($item = $Directory; $null -ne $item; $item = $item.Parent) {
        if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw 'Output parent directories must not be symlinks or junctions.'
        }
        foreach ($root in $BlockedRoots) {
            if ($item.FullName.Equals($root, $comparison)) { throw 'Output must be outside this Git repository and its worktrees.' }
        }
        if ([IO.Path]::Exists([IO.Path]::Combine($item.FullName, '.git'))) {
            throw 'Output must be outside Git working trees.'
        }
    }
}

$captureStarted = [DateTimeOffset]::UtcNow.ToString('o')
$inside = (Invoke-GitRead @('rev-parse', '--is-inside-work-tree')).TrimEnd("`r", "`n")
if ($inside -ne 'true') { throw 'RepositoryPath must be a Git working tree.' }
$top = [IO.Path]::GetFullPath((Invoke-GitRead @('rev-parse', '--show-toplevel')).TrimEnd("`r", "`n"))
$repo = $top
if (-not $OutputPath) {
    $OutputPath = [IO.Path]::Combine([IO.Path]::GetTempPath(), "vss-development-session-$SessionId.json")
}
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if ([IO.Path]::GetExtension($output) -ine '.json') { throw 'OutputPath must end in .json.' }
$directory = [IO.DirectoryInfo]::new([IO.Path]::GetDirectoryName($output))
if (-not $directory.Exists) { throw 'The output directory must already exist.' }
if ([IO.Path]::Exists($output)) { throw 'OutputPath already exists.' }

$head = (Invoke-GitRead @('rev-parse', '--verify', 'HEAD^{commit}')).TrimEnd("`r", "`n")
$branchValue = (Invoke-GitRead @('rev-parse', '--abbrev-ref', 'HEAD')).TrimEnd("`r", "`n")
$worktrees = @(Split-GitRecords (Invoke-GitRead @('worktree', 'list', '--porcelain', '-z')))
$roots = @($top)
$roots += @(foreach ($record in $worktrees) {
    if ($record.StartsWith('worktree ', [StringComparison]::Ordinal)) {
        [IO.Path]::GetFullPath($record.Substring(9))
    }
})
Check-OutputParent $directory $roots

# Disable configured conversion commands for the two operations that inspect the index/worktree.
$configKeys = @(Split-GitRecords (Invoke-GitRead @('config', '--null', '--name-only', '--list')))
$filterOverrides = @(foreach ($key in $configKeys) {
    if ($key -match '^filter\..+\.(clean|smudge|process|required)$') {
        $value = if ($Matches[1] -ieq 'required') { 'false' } else { '' }
        '-c'
        "$key=$value"
    }
})
$status = @(Split-GitRecords (Invoke-GitRead @('status', '--porcelain=v1', '-z', '--untracked-files=all', '--no-renames', '--ignore-submodules=dirty') $filterOverrides))
$staged = @(Split-GitRecords (Invoke-GitRead @('diff', '--cached', '--name-only', '-z', '--no-ext-diff', '--no-textconv', '--no-renames', '--ignore-submodules=dirty', '--') $filterOverrides))
$unstaged = @(Split-GitRecords (Invoke-GitRead @('diff', '--name-only', '-z', '--no-ext-diff', '--no-textconv', '--no-renames', '--ignore-submodules=dirty', '--') $filterOverrides))
$changes = @(foreach ($record in $status) {
    if ($record.Length -lt 4 -or $record[2] -ne ' ') { throw 'Invalid Git porcelain status record.' }
    [ordered]@{ path = $record.Substring(3); status = $record.Substring(0, 2) }
})

$report = [ordered]@{
    schema = 'vss.development-session.bridge'
    version = '0.1'
    schemaStatus = 'proposed'
    DevelopmentSession = [ordered]@{
        sessionId = $SessionId.ToString()
        taskId = $TaskId
        roleId = $RoleId
        repositoryPath = $top
        captureStartedUtc = $captureStarted
        captureEndedUtc = [DateTimeOffset]::UtcNow.ToString('o')
    }
    GitSnapshot = [ordered]@{
        head = $head
        branch = if ($branchValue -ceq 'HEAD') { $null } else { $branchValue }
        detached = $branchValue -ceq 'HEAD'
        clean = $changes.Count -eq 0
        worktreePorcelainRecords = $worktrees
        stagedDiffNames = $staged
        unstagedDiffNames = $unstaged
    }
    FileChange = $changes
    Evidence = $evidence.ToArray()
    DevelopmentReport = [ordered]@{
        A = [ordered]@{ label = '本轮概览'; type = 'session_overview'; taskId = $TaskId; roleId = $RoleId; sessionId = $SessionId.ToString() }
        B = [ordered]@{ label = '开发成果'; type = 'development_outcomes'; source = 'operator_declaration'; summary = $DeclaredSummary }
        C = [ordered]@{
            label = 'Git变更'; type = 'git_changes'
            observedHead = $head; pullRequest = $null; remoteSync = $null; snapshotAtomic = $false
            observedWorkingTreeChangeCount = $changes.Count; source = @('GitSnapshot', 'FileChange')
        }
        D = [ordered]@{
            label = '质量验证'; type = 'quality_validation'
            gitEvidenceSource = 'Evidence'; executedGitCommandCount = $evidence.Count
            testResults = @(); review = $null
            coverage = 'No test or independent review results collected by this invocation.'
        }
        E = [ordered]@{
            label = '项目进度'; type = 'project_progress'; progress = @(); heartbeat = $null
            coverage = 'Project status and heartbeat were not observed.'
        }
        F = [ordered]@{
            label = '风险问题'; type = 'risks_and_issues'; risks = @(); issues = @()
            coverage = 'Risks and issues were not assessed.'
        }
        G = [ordered]@{
            label = '下一步'; type = 'next_steps'; next_actions = @()
            coverage = 'No next actions were collected.'
        }
    }
}

# Publish only fully serialized bytes. The move is on the same volume and cannot replace an existing output.
$json = ($report | ConvertTo-Json -Depth 10) + [Environment]::NewLine
$temp = [IO.Path]::Combine($directory.FullName, ".vss-session-$([guid]::NewGuid()).partial")
$ownsTemp = $false
try {
    $stream = [IO.File]::Open($temp, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
    $ownsTemp = $true
    try {
        $bytes = $utf8.GetBytes($json)
        $stream.Write($bytes, 0, $bytes.Length)
    } finally {
        $stream.Dispose()
    }
    [IO.File]::Move($temp, $output)
    $ownsTemp = $false
} finally {
    if ($ownsTemp) { [IO.File]::Delete($temp) }
}
Write-Output $output
