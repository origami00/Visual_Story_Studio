[CmdletBinding()]
param([switch]$AsTestUser, [switch]$ScaleOnly)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

function Invoke-NativeCheck([string]$Executable, [string[]]$Arguments) {
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "Validation process exited with code $LASTEXITCODE."
    }
}

function Invoke-RecordedCheck([string]$Name, [scriptblock]$Check) {
    try {
        & $Check
    } catch {
        $failedChecks.Add($Name)
        Write-Warning "Check '$Name' failed. $($_.Exception.Message)"
    }
}

if ($AsTestUser) {
    $test = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if ($identity.User.Value -cne $test.sid -or $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Dashboard validation requires the provisioned standard Windows user.'
    }
    $localAppData = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    if (-not $localAppData) { throw 'The standard Windows user profile did not load.' }
    $testTemp = Join-Path $localAppData 'Temp'
    [void](New-Item -ItemType Directory -Path $testTemp -Force)
    $env:TEMP = $testTemp
    $env:TMP = $testTemp
    $env:Path = "$($test.rust_bin);$($test.git_bin);$PSHOME;$env:Path"
    if ($test.scale_only) {
        Remove-Item Env:VSS_DDP09_SCALE_SMOKE -ErrorAction SilentlyContinue
        Invoke-NativeCheck $test.fixture @('runtime::tests::scale::profile_full_history', '--ignored', '--exact', '--nocapture')
        return
    }
    $env:VSS_FIXTURE_EXE = $test.fixture
    $env:VSS_DASHBOARD_FIXTURE_REPORTS = '1'
    $failedChecks = [Collections.Generic.List[string]]::new()
    Write-Output 'Dashboard checks are running as a standard Windows user with a separate profile.'

    Push-Location (Join-Path $test.workspace 'dashboard/service')
    try {
        foreach ($binary in $test.test_binaries) {
            Invoke-RecordedCheck (Split-Path -Leaf $binary) { Invoke-NativeCheck $binary @() }
        }
    } finally { Pop-Location }

    Set-Location -LiteralPath $test.workspace
    Invoke-RecordedCheck 'report-browser' {
        Invoke-NativeCheck $test.node @('dashboard/web/e2e/runtime-browser.mjs')
    }
    Invoke-RecordedCheck 'graceful-restart' {
        Invoke-NativeCheck $test.node @('dashboard/web/e2e/restart-browser.mjs')
    }
    Invoke-RecordedCheck 'forced-restart' {
        Invoke-NativeCheck $test.node @('dashboard/web/e2e/restart-browser.mjs', '--force-stop')
    }

    Invoke-RecordedCheck 'release-launcher' {
        $first = ./scripts/dashboard/start-dashboard.ps1 -Environment Development -VerifyOnly
        $second = ./scripts/dashboard/start-dashboard.ps1 -Environment Development -VerifyOnly
        $staging = ./scripts/dashboard/start-dashboard.ps1 -Environment Staging -VerifyOnly
        if (-not $first.Instance -or $first.Instance -cne $second.Instance) { throw 'Development instance changed after shutdown.' }
        if (-not $staging.Instance -or $staging.Instance -ceq $first.Instance) { throw 'Staging must have a distinct instance.' }
        $first, $second, $staging | Select-Object Origin,Environment,Instance | ConvertTo-Json -Compress
    }

    if ($test.github_token) {
        Invoke-RecordedCheck 'private-github' {
            try {
                $env:GITHUB_REPOSITORY = $test.repository
                $env:GITHUB_REPOSITORY_ID = $test.repository_id
                $env:VSS_CI_PULL_NUMBER = $test.pull_number
                $env:VSS_CI_PULL_HEAD = $test.head
                $env:VSS_CI_GITHUB_TOKEN = $test.github_token
                Invoke-NativeCheck $test.fixture @('runtime::tests::github_private_read_smoke', '--ignored', '--exact', '--nocapture')
            } finally {
                Remove-Item Env:VSS_CI_GITHUB_TOKEN -ErrorAction SilentlyContinue
            }
        }
    }
    if ($failedChecks.Contains('graceful-restart')) {
        Write-Warning 'Timing profile skipped because the graceful restart check failed.'
    } else {
        Invoke-RecordedCheck 'latency-profile' {
            Invoke-NativeCheck $test.node @('dashboard/web/e2e/profile-round.mjs', '20')
        }
    }
    if ($failedChecks.Count) {
        throw ('Failed standard-user checks ' + ($failedChecks -join ', '))
    }
    return
}

if (-not $IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted') {
    throw 'The disposable test account is provisioned only on a GitHub-hosted Windows runner.'
}
$readToken = $null
if ($env:VSS_CI_READ_PRIVATE -ceq 'true') {
    $readToken = $env:VSS_CI_GITHUB_TOKEN
}
Remove-Item Env:VSS_CI_GITHUB_TOKEN -ErrorAction SilentlyContinue
if ($env:VSS_CI_READ_PRIVATE -ceq 'true') {
    if ($env:GITHUB_EVENT_NAME -cne 'pull_request' -or
        $env:VSS_CI_PULL_NUMBER -cnotmatch '^[1-9][0-9]*$' -or
        $env:VSS_CI_PULL_HEAD -cnotmatch '^[0-9a-f]{40}$' -or
        $env:VSS_CI_PULL_HEAD -cne $env:EXPECTED_SHA -or -not $readToken) {
        throw 'The private read check requires same-repository PR metadata and its read-only Actions token.'
    }
} else {
    Write-Output 'Private GitHub PR read check skipped outside a same-repository pull request.'
}
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
Set-Location -LiteralPath $repo
$scaleArguments = if ($ScaleOnly) { @('--release', '--lib') } else { @() }
$messages = cargo +1.100.0 test --locked --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc --no-run --message-format=json @scaleArguments
if ($LASTEXITCODE -ne 0) {
    $messages | ForEach-Object {
        $message = $_ | ConvertFrom-Json
        if ($message.message.rendered) { Write-Output $message.message.rendered }
    }
    throw 'Cannot build the native Dashboard test binaries.'
}
$artifacts = @($messages | ForEach-Object { ConvertFrom-Json -InputObject $_ } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable })
$fixtures = @($artifacts | Where-Object { $_.target.kind -contains 'lib' } | Select-Object -ExpandProperty executable)
if ($fixtures.Count -ne 1) { throw 'The Dashboard libtest executable did not resolve uniquely.' }
$rustRoot = rustc +1.100.0 --print sysroot
if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve the audited Rust toolchain.' }
$rustRoot = ($rustRoot | Select-Object -Last 1).Trim()
if (-not (Test-Path -LiteralPath (Join-Path $rustRoot 'bin/rustc.exe') -PathType Leaf)) {
    throw 'The audited Rust toolchain has no rustc.exe.'
}

# The Dashboard collector accepts the cmd and mingw entry points from Git for Windows.
$gitEntry = Join-Path $env:ProgramFiles 'Git/cmd/git.exe'
if (-not (Test-Path -LiteralPath $gitEntry -PathType Leaf)) {
    throw 'The admitted Git for Windows cmd entry point is missing.'
}
Invoke-NativeCheck $gitEntry @('--version')

$accountName = 'VssCi' + [Guid]::NewGuid().ToString('N').Substring(0, 12)
$password = ConvertTo-SecureString ('Vss!' + [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))) -AsPlainText -Force
$account = New-LocalUser -Name $accountName -Password $password -Description 'Disposable Visual Story Studio CI user'
try {
    $users = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
    if (-not ((Get-LocalGroupMember -SID $users).SID.Value -contains $account.SID.Value)) {
        Add-LocalGroupMember -SID $users -Member $account
    }
    $acl = "*$($account.SID.Value):(OI)(CI)(RX)"
    foreach ($path in @($repo, $rustRoot)) {
        & icacls.exe $path /grant:r $acl | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Cannot grant the test account read access to its inputs.' }
    }

    $inputJson = @{
        workspace = $repo
        sid = $account.SID.Value
        fixture = $fixtures[0]
        test_binaries = @($artifacts | Select-Object -ExpandProperty executable)
        rust_bin = Join-Path $rustRoot 'bin'
        git_bin = Split-Path -Parent $gitEntry
        node = if ($ScaleOnly) { $null } else { (Get-Command node.exe).Source }
        scale_only = [bool]$ScaleOnly
        repository = $env:GITHUB_REPOSITORY
        repository_id = $env:GITHUB_REPOSITORY_ID
        pull_number = $env:VSS_CI_PULL_NUMBER
        head = $env:VSS_CI_PULL_HEAD
        github_token = $readToken
    } | ConvertTo-Json -Compress
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = Join-Path $PSHOME 'pwsh.exe'
    $start.WorkingDirectory = $repo
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.UserName = $accountName
    $start.Domain = $env:COMPUTERNAME
    $start.Password = $password
    $start.LoadUserProfile = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($arg in @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $PSCommandPath, '-AsTestUser')) {
        $start.ArgumentList.Add($arg)
    }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.StandardInput.WriteLine($inputJson)
        $process.StandardInput.Close()
        if (-not $process.WaitForExit(900000)) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
            throw 'Standard-user Dashboard validation timed out.'
        }
        [Console]::Out.Write($stdout.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult())
        [Console]::Error.Write($stderr.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult())
        if ($process.ExitCode -ne 0) { throw "Standard-user validation exited with code $($process.ExitCode)." }
    } finally {
        if (-not $process.HasExited) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
        }
        $process.Dispose()
    }
} finally {
    Remove-LocalUser -SID $account.SID
    $password.Dispose()
}
