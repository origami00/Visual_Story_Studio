#Requires -Version 7.4
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$export = Join-Path $PSScriptRoot '../../scripts/development/Export-DevelopmentSession.ps1'
$fixture = Join-Path ([IO.Path]::GetTempPath()) "vss session test $([guid]::NewGuid())"
$repo = Join-Path $fixture 'sample repo'
$peer = Join-Path $fixture 'linked repo'
$result = Join-Path $fixture 'observed evidence.json'
$session = [guid]::NewGuid()

function GitFixture([string[]]$Arguments) {
    $value = & git -C $repo @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Fixture git failed: $Arguments" }
    return $value
}
function Assert([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}
function Assert-Throws([scriptblock]$Action, [string]$Pattern) {
    try {
        & $Action | Out-Null
    } catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        return
    }
    throw "Expected failure matching: $Pattern"
}

[void][IO.Directory]::CreateDirectory($repo)
try {
    $run = @{
        TaskId = 'INT-002'
        RoleId = 'F01'
        SessionId = $session
        RepositoryPath = $repo
        OutputPath = $result
        DeclaredSummary = 'Fixture declaration'
    }
    Assert-Throws { & $export @run -RepositoryPath $fixture } 'rev-parse.*failed'
    Assert (-not [IO.File]::Exists($result)) 'Nonrepository invocation produced output.'
    GitFixture @('init', '-q', '-b', 'fixture-branch')
    Assert-Throws { & $export @run } 'rev-parse.*failed'
    Assert (-not [IO.File]::Exists($result)) 'Unborn HEAD invocation produced output.'
    $tracked = Join-Path $repo 'tracked file.txt'
    $staged = Join-Path $repo 'staged file.txt'
    Set-Content -LiteralPath $tracked -Value 'base'
    Set-Content -LiteralPath $staged -Value 'base'
    GitFixture @('add', '--', '.')
    GitFixture @('-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', '-c', 'commit.gpgSign=false', '-c', 'core.hooksPath=NUL', 'commit', '-qm', 'fixture base')
    $expectedHead = GitFixture @('rev-parse', 'HEAD')
    GitFixture @('worktree', 'add', '-q', '--detach', $peer)
    Set-Content -LiteralPath $tracked -Value 'modified'
    Set-Content -LiteralPath $staged -Value 'staged'
    GitFixture @('add', '--', 'staged file.txt')
    $untracked = '未跟踪 文件.txt'
    Set-Content -LiteralPath (Join-Path $repo $untracked) -Value 'fixture'

    Assert-Throws { & $export @run -OutputPath (Join-Path $repo 'invalid.json') } 'outside'
    Assert-Throws { & $export @run -OutputPath (Join-Path $peer 'invalid.json') } 'outside'
    # Force tracked paths through an installed filter that fails if accidentally invoked.
    Set-Content -LiteralPath (Join-Path $repo '.gitattributes') -Value 'tracked* filter=fixture'
    GitFixture @('config', 'filter.fixture.process', 'false')
    GitFixture @('config', 'filter.fixture.required', 'true')
    $actual = & $export @run
    $before = Get-Content -LiteralPath $actual -Raw -Encoding utf8
    $e = $before | ConvertFrom-Json
    Assert ($actual -eq $result) 'Wrong output path.'
    Assert ($e.version -ceq '0.1' -and $e.schemaStatus -ceq 'proposed') 'Wrong schema metadata.'
    Assert ($e.DevelopmentSession.sessionId -ceq $session.ToString()) 'Wrong session.'
    Assert ($e.GitSnapshot.branch -ceq 'fixture-branch' -and $e.GitSnapshot.head -ceq $expectedHead) 'Wrong Git identity.'
    Assert (-not $e.GitSnapshot.clean) 'Dirty working tree reported clean.'
    Assert ($e.GitSnapshot.stagedDiffNames -contains 'staged file.txt') 'Staged diff name missing.'
    Assert ($e.GitSnapshot.unstagedDiffNames -contains 'tracked file.txt') 'Unstaged diff name missing.'
    Assert (@($e.GitSnapshot.worktreePorcelainRecords | Where-Object { $_ -like 'worktree *linked repo' }).Count -eq 1) 'Linked worktree missing.'
    $status = @{}
    foreach ($change in $e.FileChange) { $status[$change.path] = $change.status }
    Assert ($status['staged file.txt'] -ceq 'M ' -and $status['tracked file.txt'] -ceq ' M' -and $status[$untracked] -ceq '??') 'Incorrect status records.'
    Assert ($e.Evidence.Count -eq 9) 'Git command evidence missing.'
    foreach ($record in $e.Evidence) {
        Assert ($record.exitCode -eq 0 -and $record.kind -ceq 'git_command' -and $record.arguments.Count -gt 2) 'Invalid command evidence.'
        Assert (([DateTimeOffset]$record.endedUtc) -ge ([DateTimeOffset]$record.startedUtc)) 'Invalid command timestamps.'
    }
    Assert ($e.DevelopmentReport.B.source -ceq 'operator_declaration' -and $e.DevelopmentReport.B.summary -ceq 'Fixture declaration') 'Declaration attribution missing.'
    Assert ($e.DevelopmentReport.F.testResults.Count -eq 0 -and $null -eq $e.DevelopmentReport.G.remoteSync) 'Unobserved results were reported.'
    Assert-Throws { & $export @run } 'already exists'
    Assert ((Get-Content -LiteralPath $result -Raw -Encoding utf8) -ceq $before) 'Existing output was altered.'

    $detachedPath = Join-Path $fixture 'detached.json'
    $detached = & $export @run -RepositoryPath $peer -OutputPath $detachedPath
    $d = Get-Content -LiteralPath $detached -Raw -Encoding utf8 | ConvertFrom-Json
    Assert ($d.GitSnapshot.detached -and $null -eq $d.GitSnapshot.branch -and $d.GitSnapshot.clean) 'Detached clean worktree not represented correctly.'
    Write-Output 'PASS: session evidence fixture (dirty and detached worktrees, command provenance, safe output and negative cases).'
} finally {
    # Only remove the exact temporary directory created by this fixture.
    $resolved = (Resolve-Path -LiteralPath $fixture).ProviderPath
    if ($resolved -ceq $fixture) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
