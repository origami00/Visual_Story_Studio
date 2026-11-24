[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InputDirectory,
    [Parameter(Mandatory)][string]$FixtureBinary,
    [switch]$AsTestUser
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

if (-not $IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted') {
    throw 'Upgrade smoke requires a disposable GitHub-hosted Windows runner.'
}

function Assert-DirectPath([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Resolve-Path -LiteralPath $Path).ProviderPath -ine [IO.Path]::GetFullPath($Path)) {
        throw 'An upgrade input or disposable profile path is redirected.'
    }
}

function Get-Hash([string]$Path) {
    Assert-DirectPath $Path
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Assert-File([string]$Path, $Expected) {
    if ((Get-Item -LiteralPath $Path).PSIsContainer -or
        (Get-Item -LiteralPath $Path).Length -ne $Expected.length -or
        (Get-Hash $Path) -cne $Expected.sha256) { throw "File mismatch: $Path" }
}

function Invoke-Bounded([string]$Executable, [string[]]$Arguments, [string]$InputText = '', [switch]$Fixture,
                        [string]$UninstallDirectory) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Executable
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $info.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $info.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    # The parent account process receives only system variables, never the runner's token.
    [void]$info.Environment.Remove('VSS_STAGING_UPGRADE_FIXTURE')
    if ($Fixture) { $info.Environment['VSS_STAGING_UPGRADE_FIXTURE'] = '1' }
    if ($UninstallDirectory) {
        # NSIS needs an unquoted final _?= value even when the path contains spaces.
        $info.WorkingDirectory = Split-Path -Parent $Executable
        $info.Arguments = '/S _?=' + [IO.Path]::GetFullPath($UninstallDirectory)
    } else {
        foreach ($argument in $Arguments) { $info.ArgumentList.Add($argument) }
    }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.StandardInput.Write($InputText)
        $process.StandardInput.Close()
        if (-not $process.WaitForExit(120000)) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
            throw 'Upgrade smoke child process timed out.'
        }
        $output = $stdout.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
        $errors = $stderr.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw "Upgrade child exited $($process.ExitCode): $errors" }
        return $output
    } finally {
        if (-not $process.HasExited) { $process.Kill($true); [void]$process.WaitForExit(5000) }
        $process.Dispose()
    }
}

$inputRoot = (Resolve-Path -LiteralPath $InputDirectory).ProviderPath
Assert-DirectPath $inputRoot
$fixturePath = (Resolve-Path -LiteralPath $FixtureBinary).ProviderPath
Assert-DirectPath $fixturePath
if ([IO.Path]::GetExtension($fixturePath) -ine '.exe') { throw 'Fixture must be the Windows cargo test --lib executable.' }
$inputsPath = Join-Path $inputRoot 'upgrade-inputs.json'
$packagePath = Join-Path $inputRoot 'staging-package.json'
Assert-DirectPath $inputsPath
Assert-DirectPath $packagePath
$inputs = Get-Content -LiteralPath $inputsPath -Raw | ConvertFrom-Json
$manifest = Get-Content -LiteralPath $packagePath -Raw | ConvertFrom-Json
$baselineCount = @($inputs.baselines).Count
if ($inputs.schema_version -ne 1 -or $baselineCount -lt 1 -or $baselineCount -gt 4) {
    throw 'Expected between one and four admitted upgrade baselines.'
}
$baselineShorts = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
foreach ($entry in @($inputs.candidate) + @($inputs.baselines)) {
    if ($entry.runtime_commit -cnotmatch '\A[0-9a-f]{40}\z' -or $entry.sha256 -cnotmatch '\A[0-9a-f]{64}\z') { throw 'Invalid installer identity.' }
    $short = $entry.runtime_commit.Substring(0, 8)
    if ($entry.file -cne "VSS-Dashboard-Staging-$short-Setup.exe" -or
        $entry.version -cnotmatch (('\A\d{1,5}\.\d{1,5}\.\d{1,5}-staging\+' + $short) + '\z')) { throw 'Installer filename or version mismatch.' }
    if ((Get-Hash (Join-Path $inputRoot $entry.file)) -cne $entry.sha256) { throw 'Installer SHA-256 mismatch.' }
}
foreach ($baseline in $inputs.baselines) {
    $short = $baseline.runtime_commit.Substring(0, 8)
    # The download plan supplies the reviewed release pins; do not maintain a second version table here.
    if (-not $baselineShorts.Add($short) -or $baseline.file -ceq $inputs.candidate.file) {
        throw 'Baseline installers must be distinct from each other and from the candidate.'
    }
}
$candidate = $inputs.candidate
if ($candidate.packager_commit -cnotmatch '\A[0-9a-f]{40}\z' -or
    $manifest.schema_version -ne 1 -or $manifest.environment -cne 'staging' -or
    $manifest.runtime_commit -cne $candidate.runtime_commit -or $manifest.packager_commit -cne $candidate.packager_commit -or
    $manifest.version -cne $candidate.version -or $manifest.installer.file -cne $candidate.file -or
    $manifest.installer.sha256 -cne $candidate.sha256 -or $manifest.installer.length -le 0) {
    throw 'Candidate does not match the original package artifact manifest.'
}
Assert-File (Join-Path $inputRoot $candidate.file) $manifest.installer
$expectedPaths = @('Start-Staging.cmd', 'README.txt', 'scripts/dashboard/start-dashboard.ps1',
    'dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe',
    'dashboard/web/dist/index.html', 'dashboard/web/dist/assets/app.js', 'dashboard/web/dist/assets/app.css')
$seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($file in $manifest.payload) {
    if ($file.path -cnotin $expectedPaths -or -not $seen.Add($file.path) -or
        $file.sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or $file.length -le 0) { throw 'Invalid candidate payload inventory.' }
}
if ($seen.Count -ne 7) { throw 'Candidate must contain the seven admitted payload files.' }

if ($AsTestUser) {
    $test = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if ($identity.User.Value -cne $test.sid -or $identity.Name -cnotmatch '\\VssUpg[0-9a-f]{12}\z' -or
        $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Upgrade requires the provisioned standard user.' }
    $selected = @($inputs.baselines | Where-Object { $_.runtime_commit -ceq $test.baseline_commit })
    if ($selected.Count -ne 1 -or (Get-Hash $fixturePath) -cne $test.fixture_sha256) { throw 'Upgrade child inputs changed.' }
    $baseline = $selected[0]
    $profile = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
    $local = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    $programs = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs, [Environment+SpecialFolderOption]::Create)
    foreach ($path in @($profile, $local, $programs)) {
        if (-not $path -or (-not ([IO.Path]::GetFullPath($path)).StartsWith($profile + '\', [StringComparison]::OrdinalIgnoreCase) -and $path -ine $profile)) {
            throw 'Known Folders must belong to the disposable user profile.'
        }
        Assert-DirectPath $path
    }
    $env:LOCALAPPDATA = $local
    $env:APPDATA = [Environment]::GetFolderPath([Environment+SpecialFolder]::ApplicationData)
    $env:USERPROFILE = $profile
    $env:TEMP = Join-Path $local 'Temp'
    $env:TMP = $env:TEMP
    [void](New-Item -ItemType Directory -Path $env:TEMP -Force)
    $install = Join-Path $local 'Programs/VSS Dashboard Staging'
    $link = Join-Path $programs 'Visual Story Studio Dashboard Staging.lnk'
    $registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\VSSDashboardStaging'
    $store = Join-Path $local 'VisualStoryStudio/Dashboard/Staging'
    $production = Join-Path $local 'VisualStoryStudio/Dashboard/Production'
    foreach ($path in @($install, $link, $registry, $store, $production)) {
        if (Test-Path -LiteralPath $path) { throw 'Upgrade smoke requires a fresh disposable profile.' }
    }
    $launcher = Join-Path $install 'scripts/dashboard/start-dashboard.ps1'
    $binary = Join-Path $install 'dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe'
    $project = '10000000-0000-4000-8000-000000000091'
    $task = '20000000-0000-4000-8000-000000000091'
    $session = '30000000-0000-4000-8000-000000000091'
    $binding = @{ project_id = $project; source_id = 'staging-upgrade-fixture'; principal_id = 'staging-upgrade-operator'; task_uuids = @($task) }

    function Assert-Installed([string]$Version, [switch]$CandidatePayload) {
        Assert-DirectPath $install
        $entry = Get-ItemProperty -LiteralPath $registry
        if ($entry.DisplayVersion -cne $Version -or $entry.InstallLocation.TrimEnd('\') -ine $install.TrimEnd('\')) { throw 'HKCU version or installation directory mismatch.' }
        foreach ($relative in $expectedPaths) {
            $path = Join-Path $install $relative
            $ancestor = Split-Path -Parent $path
            while ($ancestor.Length -ge $install.Length) {
                Assert-DirectPath $ancestor
                if ($ancestor -ieq $install) { break }
                $ancestor = Split-Path -Parent $ancestor
            }
            Assert-DirectPath $path
            if ((Get-Item -LiteralPath $path).PSIsContainer) { throw 'Installed payload is not a file.' }
        }
        if ($CandidatePayload) { foreach ($file in $manifest.payload) { Assert-File (Join-Path $install $file.path) $file } }
        Assert-DirectPath $link
    }
    function Get-Readiness([switch]$Bound) {
        $parameters = @{ Environment = 'Staging'; VerifyOnly = $true }
        if ($Bound) { $parameters.ProjectId = [guid]$project }
        # The official launcher has bounded readiness and shutdown waits; the parent also bounds this account process.
        $ready = & $launcher @parameters
        if ($ready.Environment -cne 'staging' -or $ready.Origin -cne 'http://127.0.0.1:4311' -or -not $ready.Instance -or
            ($Bound -and $ready.Project -cne $project)) { throw 'Installed official launcher readiness mismatch.' }
        return $ready
    }
    function Invoke-Report([hashtable]$Action) {
        $json = @{ binding = $binding; action = $Action } | ConvertTo-Json -Depth 8 -Compress
        return (Invoke-Bounded $binary @('report-round', 'staging') $json | ConvertFrom-Json)
    }
    function Get-StoreSnapshot {
        Assert-DirectPath $store
        $directories = [Collections.Generic.Queue[string]]::new()
        $directories.Enqueue($store)
        $files = [Collections.Generic.List[object]]::new()
        while ($directories.Count) {
            $directory = $directories.Dequeue()
            Assert-DirectPath $directory
            foreach ($item in Get-ChildItem -LiteralPath $directory -Force) {
                Assert-DirectPath $item.FullName
                if ($item.PSIsContainer) { $directories.Enqueue($item.FullName) } else {
                    $relative = [IO.Path]::GetRelativePath($store, $item.FullName).Replace('\', '/')
                    $files.Add([pscustomobject]@{ path = $relative; sha256 = Get-Hash $item.FullName; length = $item.Length })
                }
            }
        }
        if (-not $files.Count) { throw 'Synthetic Stage data is missing.' }
        return @($files.ToArray() | Sort-Object path)
    }
    function Assert-Snapshot($Before) {
        $after = @(Get-StoreSnapshot)
        if (($Before | ConvertTo-Json -Depth 4 -Compress) -cne ($after | ConvertTo-Json -Depth 4 -Compress)) { throw 'Synthetic Stage file bytes changed.' }
    }
    function Assert-Report($Report, $Receipt) {
        if ($Report.session_id -cne $session -or $Report.report_id -cne $Receipt.report_id -or
            $Report.revision -ne $Receipt.revision -or $Report.content_hash -cne $Receipt.content_hash -or
            (@($Report.sections | ForEach-Object { $_.code }) -join ',') -cne 'A,B,C,D,E,F,G') { throw 'Sealed report identity, content hash, revision or A-G sections changed.' }
    }

    [void](Invoke-Bounded (Join-Path $inputRoot $baseline.file) @('/S'))
    Assert-Installed $baseline.version
    $oldBinaryHash = Get-Hash $binary
    $initialReady = Get-Readiness
    $fixtureOutput = Invoke-Bounded $fixturePath @('--ignored', '--exact', 'runtime::tests::staging_upgrade::seed_installed_staging_upgrade_registry', '--nocapture') -Fixture
    if ($fixtureOutput -notmatch 'test result: ok\. 1 passed;' -or $fixtureOutput -notmatch 'seed_installed_staging_upgrade_registry') { throw 'The exact registry fixture test did not run and pass once.' }
    $created = Invoke-Report @{ operation = 'create'; key = [guid]::NewGuid().ToString(); request = @{ session_id = $session; task_uuids = @($task); goal = 'Synthetic upgrade report preservation' } }
    if ($created.session_id -cne $session -or $created.session_version -ne 0) { throw 'Old installed runtime did not create the synthetic session.' }
    $first = Invoke-Report @{ operation = 'finalize'; key = [guid]::NewGuid().ToString(); session_id = $session; request = @{ expected_session_version = 0; summary = 'Synthetic baseline report sealed.'; evidence_ids = @(); revise = $false } }
    $second = Invoke-Report @{ operation = 'finalize'; key = [guid]::NewGuid().ToString(); session_id = $session; request = @{ expected_session_version = $first.session_version; summary = 'Synthetic baseline report revised.'; evidence_ids = @(); revise = $true } }
    if ($first.revision -ne 1 -or $second.revision -ne 2 -or -not $first.report_id -or $first.report_id -cne $second.report_id -or
        $first.content_hash -cnotmatch '\A[0-9a-f]{64}\z' -or $second.content_hash -cnotmatch '\A[0-9a-f]{64}\z' -or
        $first.content_hash -ceq $second.content_hash) { throw 'Old installed runtime did not seal two distinct revisions.' }
    $oldReady = Get-Readiness -Bound
    if ($oldReady.Instance -cne $initialReady.Instance) { throw 'Old installed instance changed before upgrade.' }
    $shell = New-Object -ComObject WScript.Shell
    try {
        $shortcut = $shell.CreateShortcut($link)
        $shortcut.TargetPath = Join-Path $PSHOME 'pwsh.exe'
        $shortcut.Arguments = "-NoLogo -NoProfile -File `"$launcher`" -Environment Staging -ProjectId $project"
        $shortcut.WorkingDirectory = $install
        $shortcut.Save()
    } finally { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell) }
    $shortcutHash = Get-Hash $link
    $beforeUpgrade = @(Get-StoreSnapshot)
    [void](Invoke-Bounded (Join-Path $inputRoot $candidate.file) @('/S'))
    Assert-Installed $candidate.version -CandidatePayload
    $newBinaryHash = Get-Hash $binary
    Assert-Snapshot $beforeUpgrade
    if ((Get-Hash $link) -cne $shortcutHash) { throw 'Upgrade changed project-bound shortcut bytes.' }
    $newReady = Get-Readiness -Bound
    if ($newReady.Instance -cne $oldReady.Instance) { throw 'Upgrade changed the Staging instance identity.' }
    $readFirst = Invoke-Report @{ operation = 'read'; session_id = $session; revision = 1 }
    $readSecond = Invoke-Report @{ operation = 'read'; session_id = $session; revision = 2 }
    Assert-Report $readFirst $first
    Assert-Report $readSecond $second
    $beforeUninstall = @(Get-StoreSnapshot)
    $uninstaller = Join-Path $install 'Uninstall.exe'
    $uninstallerHash = Get-Hash $uninstaller
    Assert-DirectPath $env:TEMP
    # Run the actual uninstaller outside the install directory and wait for its work to finish.
    $uninstallerCopy = Join-Path $env:TEMP ('vss-staging-uninstall-' + [guid]::NewGuid().ToString('N') + '.exe')
    try {
        Copy-Item -LiteralPath $uninstaller -Destination $uninstallerCopy
        if ((Get-Hash $uninstallerCopy) -cne $uninstallerHash) { throw 'Copied Staging uninstaller SHA-256 differs.' }
        [void](Invoke-Bounded -Executable $uninstallerCopy -UninstallDirectory $install)
    } finally {
        if (Test-Path -LiteralPath $uninstallerCopy) { Remove-Item -LiteralPath $uninstallerCopy -Force }
    }
    $remaining = @(
        if (Test-Path -LiteralPath $install) { 'program directory' }
        if (Test-Path -LiteralPath $registry) { 'HKCU registration' }
        if (Test-Path -LiteralPath $link) { 'Start menu shortcut' }
    )
    if ($remaining.Count) {
        throw "Staging upgrade from $($baseline.version) to $($candidate.version) left after uninstall: $($remaining -join ', ')."
    }
    Assert-Snapshot $beforeUninstall
    if (Test-Path -LiteralPath $production) { throw 'Staging upgrade unexpectedly created a Production store.' }
    [ordered]@{
        schema_version = 1; environment = 'staging'; standard_user = $true; account_sid = $identity.User.Value
        baseline = $baseline; candidate = $candidate; installed_old_binary_sha256 = $oldBinaryHash
        installed_candidate_binary_sha256 = $newBinaryHash
        baseline_installer_sha256 = Get-Hash (Join-Path $inputRoot $baseline.file)
        candidate_installer_sha256 = Get-Hash (Join-Path $inputRoot $candidate.file)
        fixture_sha256 = $test.fixture_sha256; project_id = $project; repository_id = '429591'; session_id = $session
        revisions = @($first, $second); readbacks = @($readFirst, $readSecond); instance = $newReady.Instance
        readiness = @($initialReady, $oldReady, $newReady)
        shortcut_sha256 = $shortcutHash; before_upgrade = $beforeUpgrade; retained_after_uninstall = $beforeUninstall
        checks = @('original-baseline-install', 'official-old-readiness', 'standard-user-fixture-seed', 'old-runtime-create-two-finalizes',
            'bound-old-readiness', 'candidate-overlay-install', 'candidate-hkcu-and-seven-payload-hashes', 'shortcut-bytes-preserved',
            'stage-bytes-preserved-before-new-launch', 'instance-preserved', 'both-sealed-revisions-read-with-A-G',
            'uninstall-program-hkcu-shortcut', 'synthetic-data-preserved', 'production-store-absent')
        completed_utc = [DateTime]::UtcNow.ToString('o')
    } | ConvertTo-Json -Depth 20 -Compress
    return
}

$evidencePath = Join-Path $inputRoot 'staging-upgrades.json'
if (Test-Path -LiteralPath $evidencePath) { throw 'Use an input directory without stale upgrade evidence.' }
$fixtureHash = Get-Hash $fixturePath
$results = [Collections.Generic.List[object]]::new()
foreach ($baseline in $inputs.baselines) {
    $accountName = 'VssUpg' + [guid]::NewGuid().ToString('N').Substring(0, 12)
    $password = ConvertTo-SecureString ('Vss!' + [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))) -AsPlainText -Force
    $account = New-LocalUser -Name $accountName -Password $password -Description 'Disposable VSS cross-version upgrade user'
    $harness = Join-Path $env:RUNNER_TEMP ('vss-staging-upgrade-' + [guid]::NewGuid().ToString('N'))
    $script = Join-Path $harness 'dashboard-staging-upgrade-smoke.ps1'
    $fixtureCopy = Join-Path $harness 'staging-upgrade-fixture.exe'
    try {
        [void](New-Item -ItemType Directory -Path $harness)
        Copy-Item -LiteralPath $PSCommandPath -Destination $script
        Copy-Item -LiteralPath $fixturePath -Destination $fixtureCopy
        if ((Get-Hash $fixtureCopy) -cne $fixtureHash) { throw 'Copied fixture differs.' }
        $users = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
        if (-not @(Get-LocalGroupMember -SID $users | Where-Object { $_.SID.Value -ceq $account.SID.Value }).Count) { Add-LocalGroupMember -SID $users -Member $account }
        foreach ($path in @($inputRoot, $harness)) {
            & icacls.exe $path /grant:r "*$($account.SID.Value):(OI)(CI)(RX)" | Out-Null
            if ($LASTEXITCODE -ne 0) { throw 'Cannot grant upgrade user read access to isolated inputs.' }
        }
        $start = [Diagnostics.ProcessStartInfo]::new()
        $start.FileName = Join-Path $PSHOME 'pwsh.exe'
        $start.WorkingDirectory = $inputRoot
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
        $start.Environment.Clear()
        foreach ($name in @('SystemRoot', 'windir', 'SystemDrive', 'ComSpec', 'COMPUTERNAME', 'OS',
                            'ProgramFiles', 'ProgramFiles(x86)', 'ProgramW6432', 'PROCESSOR_ARCHITECTURE')) {
            $value = [Environment]::GetEnvironmentVariable($name)
            if ($value) { $start.Environment[$name] = $value }
        }
        $start.Environment['Path'] = "$PSHOME;$env:SystemRoot\System32;$env:SystemRoot"
        $start.Environment['GITHUB_ACTIONS'] = 'true'
        $start.Environment['RUNNER_ENVIRONMENT'] = 'github-hosted'
        foreach ($argument in @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $script, '-InputDirectory', $inputRoot, '-FixtureBinary', $fixtureCopy, '-AsTestUser')) { $start.ArgumentList.Add($argument) }
        $process = [Diagnostics.Process]::Start($start)
        try {
            $stdout = $process.StandardOutput.ReadToEndAsync()
            $stderr = $process.StandardError.ReadToEndAsync()
            $process.StandardInput.WriteLine((@{ sid = $account.SID.Value; baseline_commit = $baseline.runtime_commit; fixture_sha256 = $fixtureHash } | ConvertTo-Json -Compress))
            $process.StandardInput.Close()
            if (-not $process.WaitForExit(900000)) {
                $process.Kill($true)
                [void]$process.WaitForExit(5000)
                throw 'Standard-user upgrade account process timed out.'
            }
            $output = $stdout.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
            $errors = $stderr.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
            if ($process.ExitCode -ne 0) { throw "Upgrade account process exited $($process.ExitCode): $errors" }
            $result = $output | ConvertFrom-Json
            if (-not $result.standard_user -or $result.account_sid -cne $account.SID.Value -or $result.fixture_sha256 -cne $fixtureHash -or
                $result.baseline.runtime_commit -cne $baseline.runtime_commit -or $result.baseline.sha256 -cne $baseline.sha256 -or
                $result.baseline.version -cne $baseline.version -or $result.baseline_installer_sha256 -cne $baseline.sha256 -or
                $result.candidate.runtime_commit -cne $candidate.runtime_commit -or $result.candidate.packager_commit -cne $candidate.packager_commit -or
                $result.candidate.sha256 -cne $candidate.sha256 -or $result.candidate.version -cne $candidate.version -or
                $result.candidate_installer_sha256 -cne $candidate.sha256) { throw 'Upgrade result identity mismatch.' }
            $results.Add($result)
        } finally {
            if (-not $process.HasExited) { $process.Kill($true); [void]$process.WaitForExit(5000) }
            $process.Dispose()
        }
    } finally {
        try { Remove-LocalUser -SID $account.SID } finally {
            $password.Dispose()
            foreach ($path in @($script, $fixtureCopy)) { if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path } }
            if ((Test-Path -LiteralPath $harness -PathType Container) -and -not @(Get-ChildItem -LiteralPath $harness -Force).Count) { Remove-Item -LiteralPath $harness }
        }
    }
}
$accounts = @($results | ForEach-Object account_sid | Sort-Object -Unique)
if ($results.Count -ne $baselineCount -or $accounts.Count -ne $baselineCount) {
    throw 'Expected one distinct standard-user account for each baseline.'
}
[ordered]@{ schema_version = 1; environment = 'staging'; status = 'validation'; fixture_sha256 = $fixtureHash; upgrades = $results.ToArray(); completed_utc = [DateTime]::UtcNow.ToString('o') } |
    ConvertTo-Json -Depth 25 | Set-Content -LiteralPath $evidencePath -Encoding utf8NoBOM
Write-Output "PASS $baselineCount isolated standard-user cross-version upgrades. Evidence saved to staging-upgrades.json."
