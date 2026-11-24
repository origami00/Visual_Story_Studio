[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PackageDirectory,
    [switch]$AsTestUser
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

# This script deliberately cannot provision accounts or install on a developer PC.
if (-not $IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted') {
    throw 'Installation smoke is restricted to a disposable GitHub-hosted Windows runner.'
}

function Assert-DirectPath([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Resolve-Path -LiteralPath $Path).ProviderPath -ine [IO.Path]::GetFullPath($Path)) {
        throw 'A smoke input or profile path is redirected.'
    }
}

function Assert-File([string]$Path, $Expected) {
    Assert-DirectPath $Path
    $item = Get-Item -LiteralPath $Path
    if ($item.PSIsContainer -or $item.Length -ne $Expected.length -or
        (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() -cne $Expected.sha256) {
        throw "File length or SHA-256 mismatch: $Path"
    }
}

function Invoke-Bounded([string]$Executable, [string[]]$Arguments, [string]$InputText = '', [int]$Seconds = 120) {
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
    foreach ($argument in $Arguments) { $info.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.StandardInput.Write($InputText)
        $process.StandardInput.Close()
        if (-not $process.WaitForExit($Seconds * 1000)) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
            throw 'Installation smoke child process timed out.'
        }
        $output = $stdout.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
        $errors = $stderr.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw "Child exited $($process.ExitCode): $errors" }
        return $output
    } finally {
        if (-not $process.HasExited) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
        }
        $process.Dispose()
    }
}

$package = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
Assert-DirectPath $package
$manifestPath = Join-Path $package 'staging-package.json'
Assert-DirectPath $manifestPath
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
$short = if ($manifest.runtime_commit -cmatch '^[0-9a-f]{40}$') { $manifest.runtime_commit.Substring(0, 8) } else { throw 'Invalid runtime commit.' }
if ($manifest.schema_version -ne 1 -or $manifest.environment -cne 'staging' -or
    $manifest.version -cnotmatch (('\A\d{1,5}\.\d{1,5}\.\d{1,5}-staging\+' + $short) + '\z') -or
    $manifest.packager_commit -cnotmatch '\A[0-9a-f]{40}\z' -or
    $manifest.installer.file -cne "VSS-Dashboard-Staging-$short-Setup.exe" -or
    $manifest.installer.sha256 -cnotmatch '^[0-9a-f]{64}$' -or $manifest.installer.length -le 0) {
    throw 'Package metadata does not match the Staging contract.'
}
$expectedPaths = @('Start-Staging.cmd', 'README.txt', 'scripts/dashboard/start-dashboard.ps1',
    'dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe',
    'dashboard/web/dist/index.html', 'dashboard/web/dist/assets/app.js', 'dashboard/web/dist/assets/app.css')
$seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($file in $manifest.payload) {
    if ($file.path -cnotin $expectedPaths -or -not $seen.Add($file.path) -or
        $file.path -cnotmatch '^[A-Za-z0-9_-]+(?:[./][A-Za-z0-9_-]+)*$' -or
        $file.sha256 -cnotmatch '^[0-9a-f]{64}$' -or $file.length -le 0) {
        throw 'Payload must describe exactly the seven admitted relative files.'
    }
}
if ($seen.Count -ne 7) { throw 'Seven payload files are required.' }
$installer = Join-Path $package $manifest.installer.file
Assert-File $installer $manifest.installer

if ($AsTestUser) {
    $test = [Console]::In.ReadToEnd() | ConvertFrom-Json
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if ($identity.User.Value -cne $test.sid -or $identity.Name -cnotmatch '\\VssPkg[0-9a-f]{12}\z' -or
        $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Installation requires the newly provisioned standard CI user.'
    }
    $profile = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
    $local = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    $programs = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs, [Environment+SpecialFolderOption]::Create)
    foreach ($path in @($profile, $local, $programs)) {
        if (-not $path -or -not ([IO.Path]::GetFullPath($path)).StartsWith($profile + '\', [StringComparison]::OrdinalIgnoreCase) -and $path -ine $profile) {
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
        if (Test-Path -LiteralPath $path) { throw 'Installation smoke requires an entirely fresh disposable profile.' }
    }

    function Assert-Installed {
        Assert-DirectPath $install
        foreach ($file in $manifest.payload) {
            # Check every ancestor too: an installed directory junction cannot redirect the hash check.
            $candidate = Join-Path $install $file.path
            $ancestor = Split-Path -Parent $candidate
            while ($ancestor.Length -ge $install.Length) {
                Assert-DirectPath $ancestor
                if ($ancestor -ieq $install) { break }
                $ancestor = Split-Path -Parent $ancestor
            }
            Assert-File $candidate $file
        }
        $entry = Get-ItemProperty -LiteralPath $registry
        if ($entry.DisplayVersion -cne $manifest.version -or $entry.InstallLocation.TrimEnd('\') -ine $install.TrimEnd('\')) {
            throw 'Per-user uninstall registration does not match the installed package.'
        }
        if (-not (Test-Path -LiteralPath $link -PathType Leaf)) { throw 'Per-user Start Menu shortcut is missing.' }
    }

    [void](Invoke-Bounded $installer @('/S'))
    Assert-Installed
    $launcher = Join-Path $install 'scripts/dashboard/start-dashboard.ps1'
    $binary = Join-Path $install 'dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe'
    $pwsh = Join-Path $PSHOME 'pwsh.exe'
    function Get-Readiness([string]$Project = '') {
        $parameters = @{ Environment = 'Staging'; VerifyOnly = $true }
        if ($Project) {
            if ($Project -cnotmatch '\A[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\z') { throw 'Invalid synthetic project UUID.' }
            $parameters.ProjectId = [guid]$Project
        }
        $ready = & $launcher @parameters
        if ($ready.Environment -cne 'staging' -or $ready.Origin -cne 'http://127.0.0.1:4311' -or -not $ready.Instance -or
            ($Project -and $ready.Project -cne $Project)) { throw 'Installed official launcher did not verify Staging readiness.' }
        return $ready
    }
    $initialReady = Get-Readiness
    $request = '{"repository_id":"42","name":"Synthetic Staging installation smoke"}'
    $created = Invoke-Bounded $binary @('register-project', 'staging') $request | ConvertFrom-Json
    if ($created.created -ne $true) { throw 'Synthetic project was not newly registered.' }
    $boundReady = Get-Readiness $created.project_id
    $shell = New-Object -ComObject WScript.Shell
    try {
        $shortcut = $shell.CreateShortcut($link)
        $shortcut.TargetPath = $pwsh
        $shortcut.Arguments = "-NoLogo -NoProfile -File `"$launcher`" -Environment Staging -ProjectId $($created.project_id)"
        $shortcut.WorkingDirectory = $install
        $shortcut.Save()
    } finally { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell) }
    $shortcutHash = (Get-FileHash -LiteralPath $link -Algorithm SHA256).Hash
    [void](Invoke-Bounded $installer @('/S'))
    Assert-Installed
    if ((Get-FileHash -LiteralPath $link -Algorithm SHA256).Hash -cne $shortcutHash) { throw 'Same-package reinstall changed the project-bound shortcut bytes.' }
    $replayed = Invoke-Bounded $binary @('register-project', 'staging') $request | ConvertFrom-Json
    if ($replayed.created -ne $false -or $replayed.project_id -cne $created.project_id) { throw 'Same-package reinstall lost the synthetic project UUID.' }
    $reinstallReady = Get-Readiness $created.project_id
    Assert-DirectPath $store
    $retainedFiles = @(Get-ChildItem -LiteralPath $store -Recurse -File | ForEach-Object {
        Assert-DirectPath $_.FullName
        [pscustomobject]@{ path = $_.FullName; sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(); length = $_.Length }
    })
    if (-not $retainedFiles.Count) { throw 'Synthetic Staging data was not created.' }
    $uninstaller = Join-Path $install 'Uninstall.exe'
    Assert-DirectPath $uninstaller
    [void](Invoke-Bounded $uninstaller @('/S'))
    # NSIS's first process can return before its temporary uninstaller child exits.
    $deadline = [DateTime]::UtcNow.AddSeconds(90)
    while ((Test-Path -LiteralPath $install) -or (Test-Path -LiteralPath $registry) -or (Test-Path -LiteralPath $link)) {
        if ([DateTime]::UtcNow -ge $deadline) { throw 'Uninstall did not remove program, HKCU registration and shortcut within 90 seconds.' }
        Start-Sleep -Milliseconds 250
    }
    foreach ($file in $retainedFiles) { Assert-File $file.path $file }
    if (Test-Path -LiteralPath $production) { throw 'Staging installation smoke unexpectedly created a Production store.' }
    [ordered]@{
        schema_version = 1; environment = 'staging'; status = 'validation'; runtime_commit = $manifest.runtime_commit
        packager_commit = $manifest.packager_commit; version = $manifest.version; installer_sha256 = $manifest.installer.sha256
        account_sid = $identity.User.Value; standard_user = $true; synthetic_repository_id = '42'; synthetic_project_id = $created.project_id
        checks = @('package-hash', 'per-user-install', 'seven-payload-hashes', 'hkcu-registration', 'official-launcher-readiness',
            'synthetic-project-registration', 'project-bound-readiness', 'same-package-reinstall', 'shortcut-bytes-preserved',
            'project-uuid-preserved', 'uninstall-program-registration-shortcut', 'synthetic-data-preserved', 'production-store-absent')
        cross_version_upgrade_tested = $false; retained_synthetic_files = $retainedFiles.Count
        readiness = @($initialReady, $boundReady, $reinstallReady); completed_utc = [DateTime]::UtcNow.ToString('o')
    } | ConvertTo-Json -Depth 6 -Compress
    return
}

$evidencePath = Join-Path $package 'staging-install-smoke.json'
if (Test-Path -LiteralPath $evidencePath) { throw 'Use a fresh package directory without prior smoke evidence.' }
$accountName = 'VssPkg' + [Guid]::NewGuid().ToString('N').Substring(0, 12)
$password = ConvertTo-SecureString ('Vss!' + [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))) -AsPlainText -Force
$account = New-LocalUser -Name $accountName -Password $password -Description 'Disposable VSS Staging package smoke user'
$harness = Join-Path $env:RUNNER_TEMP ('vss-staging-smoke-input-' + [guid]::NewGuid().ToString('N'))
$script = Join-Path $harness 'dashboard-staging-install-smoke.ps1'
try {
    [void](New-Item -ItemType Directory -Path $harness)
    Copy-Item -LiteralPath $PSCommandPath -Destination $script
    $users = [Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
    if (-not @(Get-LocalGroupMember -SID $users | Where-Object { $_.SID.Value -ceq $account.SID.Value }).Count) {
        Add-LocalGroupMember -SID $users -Member $account
    }
    foreach ($path in @($package, $harness)) {
        & icacls.exe $path /grant:r "*$($account.SID.Value):(OI)(CI)(RX)" | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Cannot grant disposable account read access to package inputs.' }
    }
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = Join-Path $PSHOME 'pwsh.exe'
    $start.WorkingDirectory = $package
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
    # Give the disposable account the system paths it needs, without the runner's credentials.
    $start.Environment.Clear()
    foreach ($name in @('SystemRoot', 'windir', 'SystemDrive', 'ComSpec', 'COMPUTERNAME', 'OS',
                        'ProgramFiles', 'ProgramFiles(x86)', 'ProgramW6432', 'PROCESSOR_ARCHITECTURE')) {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ($value) { $start.Environment[$name] = $value }
    }
    $start.Environment['Path'] = "$PSHOME;$env:SystemRoot\System32;$env:SystemRoot"
    $start.Environment['GITHUB_ACTIONS'] = 'true'
    $start.Environment['RUNNER_ENVIRONMENT'] = 'github-hosted'
    foreach ($argument in @('-NoLogo', '-NoProfile', '-NonInteractive', '-File', $script, '-PackageDirectory', $package, '-AsTestUser')) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.StandardInput.WriteLine((@{ sid = $account.SID.Value } | ConvertTo-Json -Compress))
        $process.StandardInput.Close()
        if (-not $process.WaitForExit(600000)) {
            $process.Kill($true)
            [void]$process.WaitForExit(5000)
            throw 'Standard-user installation smoke timed out.'
        }
        $output = $stdout.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
        $errors = $stderr.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) { throw "Standard-user installation smoke exited $($process.ExitCode): $errors" }
        $evidence = $output | ConvertFrom-Json
        if ($evidence.account_sid -cne $account.SID.Value -or -not $evidence.standard_user -or
            $evidence.runtime_commit -cne $manifest.runtime_commit -or $evidence.packager_commit -cne $manifest.packager_commit -or
            $evidence.installer_sha256 -cne $manifest.installer.sha256 -or $evidence.version -cne $manifest.version) {
            throw 'Smoke evidence identity mismatch.'
        }
        $output | Set-Content -LiteralPath $evidencePath -Encoding utf8NoBOM
        Write-Output 'PASS isolated standard-user Staging installation, same-package reinstall and uninstall; evidence staging-install-smoke.json'
    } finally {
        if (-not $process.HasExited) { $process.Kill($true); [void]$process.WaitForExit(5000) }
        $process.Dispose()
    }
} finally {
    try {
        Remove-LocalUser -SID $account.SID
    } finally {
        $password.Dispose()
        if (Test-Path -LiteralPath $script -PathType Leaf) { Remove-Item -LiteralPath $script }
        if ((Test-Path -LiteralPath $harness -PathType Container) -and -not @(Get-ChildItem -LiteralPath $harness -Force).Count) {
            Remove-Item -LiteralPath $harness
        }
    }
}
