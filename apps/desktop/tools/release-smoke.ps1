#Requires -Version 5.1
<#
.SYNOPSIS
Checks a Windows x64 ZIP in a fresh, isolated exercise window.
.DESCRIPTION
Run with 64-bit Windows PowerShell 5.1 on an interactive Windows desktop.
No source checkout, Node, installation, download, or administrator access is used.
Only the supplied, hash-verified package is launched. UI Automation must find and
operate the real business form; a visible window alone never counts as success.
The new-project form is cancelled without selecting a directory or creating data.
The project center must also open with an empty list and close back to the home.
A result is retained under %TEMP%/vss-release-smoke-<random UUID>/result.json.
GNU packages contain five exact files; -Msvc requires four and forbids the DLL.
.PARAMETER ZipPath
Required path to the published ZIP. Paths containing spaces are supported.
.PARAMETER Sha256
Required independently obtained, 64-digit SHA-256 of the complete ZIP.
.PARAMETER Msvc
Select the four-file MSVC package, with a statically linked WebView2 loader.
.PARAMETER WindowTitle
Optional exact native window title required by a version-specific entry point.
.PARAMETER DevelopmentSource
Only for a Development trial. Supply the complete lowercase 40-hex source
revision independently of the ZIP. Both the folder and the full source line
must match. The archive SHA-256 is still required. Trial evidence is separate.
.EXAMPLE
powershell.exe -NoProfile -STA -File .\release-smoke.ps1 -ZipPath '.\release.zip' -Sha256 '<64 hex digits>'
.EXAMPLE
powershell.exe -NoProfile -STA -File .\release-smoke.ps1 -ZipPath '.\release.zip' -Sha256 '<64 hex digits>' -Msvc
#>
[CmdletBinding()]
param([string]$ZipPath, [string]$Sha256, [switch]$Msvc, [string]$WindowTitle = '', [string]$DevelopmentSource = '')

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
$script:LoaderSha256 = '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5'
$script:ProgramName = 'Visual Story Studio.exe'

function Assert-Smoke([bool]$Condition, [string]$Code) {
    if (!$Condition) { throw [InvalidOperationException]::new($Code) }
}
function Get-SmokeHash([IO.Stream]$Stream) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        $Stream.Position = 0
        return ([BitConverter]::ToString($hash.ComputeHash($Stream))).Replace('-', '').ToLowerInvariant()
    } finally { $hash.Dispose(); $Stream.Position = 0 }
}
function Assert-SmokePe([IO.Stream]$Stream) {
    $reader = [IO.BinaryReader]::new($Stream, [Text.Encoding]::ASCII, $true)
    try {
        Assert-Smoke ($Stream.Length -ge 256) 'PACKAGE_PE_INVALID'
        $Stream.Position = 0
        Assert-Smoke ($reader.ReadUInt16() -eq 0x5a4d) 'PACKAGE_PE_INVALID'
        $Stream.Position = 0x3c
        $pe = [long]$reader.ReadUInt32()
        Assert-Smoke ($pe -ge 64 -and $pe -le $Stream.Length - 94) 'PACKAGE_PE_INVALID'
        $Stream.Position = $pe
        Assert-Smoke ($reader.ReadUInt32() -eq 0x00004550) 'PACKAGE_PE_INVALID'
        Assert-Smoke ($reader.ReadUInt16() -eq 0x8664) 'PACKAGE_X64_REQUIRED'
        $Stream.Position = $pe + 22
        $flags = $reader.ReadUInt16()
        Assert-Smoke (($flags -band 2) -ne 0 -and ($flags -band 0x2000) -eq 0) 'PACKAGE_PE_INVALID'
        $Stream.Position = $pe + 24
        Assert-Smoke ($reader.ReadUInt16() -eq 0x20b) 'PACKAGE_X64_REQUIRED'
        $Stream.Position = $pe + 24 + 68
        Assert-Smoke ($reader.ReadUInt16() -eq 2) 'PACKAGE_GUI_REQUIRED'
    } finally { $reader.Dispose(); $Stream.Position = 0 }
}
function Read-SmokePackage([string]$Path, [string]$ExpectedSha, [string]$Destination, [bool]$StaticLoader, [string]$TrialSource = '') {
    Assert-Smoke ($ExpectedSha -cmatch '\A[0-9a-fA-F]{64}\z') 'ARCHIVE_SHA256_REQUIRED'
    $packageRoot = 'Visual Story Studio/'
    if ($PSBoundParameters.ContainsKey('TrialSource')) {
        Assert-Smoke ($TrialSource -cmatch '\A[0-9a-f]{40}\z') 'DEVELOPMENT_SOURCE_REQUIRED'
        $packageRoot = 'Visual Story Studio Development ' + $TrialSource.Substring(0, 10) + '/'
    }
    Add-Type -AssemblyName System.IO.Compression
    $source = $null; $zip = $null; $exe = $null; $dll = $null
    try {
        Assert-Smoke (([IO.File]::GetAttributes($Path) -band [IO.FileAttributes]::ReparsePoint) -eq 0) 'ARCHIVE_REPARSE_REJECTED'
        # Keep this same handle through hashing and extraction: no hash/open race.
        $source = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
        Assert-Smoke ($source.Length -gt 0 -and $source.Length -le 256MB) 'ARCHIVE_SIZE_REJECTED'
        $actual = Get-SmokeHash $source
        Assert-Smoke ($actual -ceq $ExpectedSha.ToLowerInvariant()) 'ARCHIVE_SHA256_MISMATCH'
        $zip = [IO.Compression.ZipArchive]::new($source, [IO.Compression.ZipArchiveMode]::Read, $true)
        $expected = @('Visual Story Studio.exe', 'README.txt', 'LICENSE.txt', 'ThirdPartyNotices.txt')
        if (!$StaticLoader) { $expected += 'WebView2Loader.dll' }
        Assert-Smoke ($zip.Entries.Count -eq $expected.Count) 'PACKAGE_MEMBER_COUNT'
        $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        $total = 0L
        foreach ($entry in $zip.Entries) {
            $name = $entry.FullName
            Assert-Smoke ($expected.Where({ [StringComparer]::Ordinal.Equals(($packageRoot + $_), $name) }).Count -eq 1) 'PACKAGE_MEMBER_REJECTED'
            Assert-Smoke ($seen.Add($name)) 'PACKAGE_DUPLICATE_MEMBER'
            $kind = ($entry.ExternalAttributes -shr 16) -band 0xf000
            Assert-Smoke ($kind -eq 0 -or $kind -eq 0x8000) 'PACKAGE_NONREGULAR_MEMBER'
            Assert-Smoke (($entry.ExternalAttributes -band 0x10) -eq 0) 'PACKAGE_DIRECTORY_REJECTED'
            $limit = if ($entry.Name -ceq $script:ProgramName) { 192MB } elseif ($entry.Name -ceq 'WebView2Loader.dll') { 8MB } elseif ($entry.Name -ceq 'ThirdPartyNotices.txt') { 10MB } else { 2MB }
            Assert-Smoke ($entry.Length -gt 0 -and $entry.Length -le $limit) 'PACKAGE_MEMBER_SIZE'
            $total += $entry.Length
        }
        Assert-Smoke ($total -le 208MB) 'PACKAGE_TOTAL_SIZE'
        if ($PSBoundParameters.ContainsKey('TrialSource')) {
            # windows_download.py emits a UTF-8 BOM and a second line with
            # the *full* source. The ten characters in the folder are not enough.
            $label = -join @(@(0x6e90,0x7801,0x63d0,0x4ea4) | ForEach-Object { [char]$_ })
            $entry = $zip.GetEntry($packageRoot + 'README.txt')
            $reader = [IO.StreamReader]::new($entry.Open(), [Text.UTF8Encoding]::new($true, $true), $false)
            try {
                [void]$reader.ReadLine()
                Assert-Smoke ([StringComparer]::Ordinal.Equals($reader.ReadLine(), "$label $TrialSource")) 'DEVELOPMENT_SOURCE_MISMATCH'
            } finally { $reader.Dispose() }
        }
        # Extraction starts only after the complete archive has passed validation.
        Assert-Smoke (![IO.Directory]::Exists($Destination) -and ![IO.File]::Exists($Destination)) 'OUTPUT_ALREADY_EXISTS'
        [void][IO.Directory]::CreateDirectory($Destination)
        foreach ($entry in $zip.Entries) {
            $target = Join-Path $Destination $entry.Name
            $inputStream = $entry.Open()
            $output = $null
            try {
                $output = [IO.File]::Open($target, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
                $inputStream.CopyTo($output); $output.Flush($true)
            } finally { if ($output) { $output.Dispose() }; $inputStream.Dispose() }
            Assert-Smoke (([IO.FileInfo]::new($target)).Length -eq $entry.Length) 'EXTRACTED_SIZE_MISMATCH'
        }
        $exePath = Join-Path $Destination $script:ProgramName
        # Pin executable/library against replacement until the child exits.
        $exe = [IO.File]::Open($exePath, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
        Assert-SmokePe $exe
        $exeHash = Get-SmokeHash $exe
        if (!$StaticLoader) {
            $dll = [IO.File]::Open((Join-Path $Destination 'WebView2Loader.dll'), [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::Read)
            Assert-Smoke ((Get-SmokeHash $dll) -ceq $script:LoaderSha256) 'LOADER_SHA256_MISMATCH'
        }
        $result = [pscustomobject]@{ ExePath = $exePath; ExeHandle = $exe; DllHandle = $dll; ArchiveSha256 = $actual; ExeSha256 = $exeHash }
        $exe = $null; $dll = $null
        return $result
    } finally {
        if ($exe) { $exe.Dispose() }; if ($dll) { $dll.Dispose() }
        if ($zip) { $zip.Dispose() }; if ($source) { $source.Dispose() }
    }
}
function New-SmokeStartInfo([string]$Exe, [string]$Directory, [guid]$Exercise) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $Exe
    $info.WorkingDirectory = $Directory
    $info.Arguments = '--exercise=' + $Exercise.ToString('D')
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true; $info.RedirectStandardError = $true
    foreach ($key in @($info.EnvironmentVariables.Keys)) {
        if ($key -like 'WEBVIEW2_*' -or $key -eq 'VSS_CATALOG_EXERCISE') { $info.EnvironmentVariables.Remove($key) }
    }
    # Accessibility only: no debugger listener, injected program or DOM probe.
    $info.EnvironmentVariables['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = '--force-renderer-accessibility'
    return $info
}

# The accessibility provider can hang in an unmanaged call. Run it in a child
# with a hard parent watchdog rather than trusting polling alone as a timeout.
$script:SmokeUiWorker = {
    $ErrorActionPreference = 'Stop'
    $stage = 'UIA_INITIALIZATION'
    $checks = [ordered]@{}
    try {
        Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
        $app = [Diagnostics.Process]::GetProcessById([int]$env:SMOKE_APP_PID)
        function Assert-OwnWindow {
            $app.Refresh()
            if ($app.HasExited -or $app.StartTime.ToUniversalTime().Ticks.ToString() -cne $env:SMOKE_APP_TICKS -or
                ![StringComparer]::OrdinalIgnoreCase.Equals($app.MainModule.FileName, $env:SMOKE_APP_EXE)) { throw 'PROCESS_IDENTITY_CHANGED' }
            $handle = $app.MainWindowHandle
            if ($handle -eq [IntPtr]::Zero) { throw 'WINDOW_NOT_AVAILABLE' }
            $root = [Windows.Automation.AutomationElement]::FromHandle($handle)
            $state = $root.Current
            if ($state.ProcessId -ne $app.Id -or $state.IsOffscreen -or $state.BoundingRectangle.Width -lt 100 -or $state.BoundingRectangle.Height -lt 100) { throw 'WINDOW_NOT_VISIBLE' }
            if ($env:SMOKE_WINDOW_TITLE -and $state.Name -cne $env:SMOKE_WINDOW_TITLE) { throw 'WINDOW_TITLE_MISMATCH' }
            return $root
        }
        function Label([int[]]$Values) { return -join @($Values | ForEach-Object { [char]$_ }) }
        $new = Label @(0x65b0,0x5efa,0x9879,0x76ee)
        $open = Label @(0x6253,0x5f00,0x9879,0x76ee)
        $center = Label @(0x672c,0x673a,0x9879,0x76ee,0x4e2d,0x5fc3)
        $empty = Label @(0x8fd8,0x6ca1,0x6709,0x672c,0x673a,0x9879,0x76ee)
        $name = Label @(0x9879,0x76ee,0x540d,0x79f0)
        $folder = Label @(0x9009,0x62e9,0x7a7a,0x6587,0x4ef6,0x5939)
        $cancel = Label @(0x53d6,0x6d88)
        $create = Label @(0x521b,0x5efa,0x9879,0x76ee)
        $centerSearch = Label @(0x641c,0x7d22,0x672c,0x673a,0x9879,0x76ee)
        $centerRefresh = Label @(0x5237,0x65b0,0x767b,0x8bb0,0x6e05,0x5355)
        $centerClose = Label @(0x5173,0x95ed,0x9879,0x76ee,0x4e2d,0x5fc3)
        $centerEmpty = Label @(0x6ca1,0x6709,0x53ef,0x663e,0x793a,0x7684,0x672c,0x673a,0x9879,0x76ee,0x3002)
        $centerCount = Label @(0x30,0x4e2a,0x9879,0x76ee)
        $timer = [Diagnostics.Stopwatch]::StartNew()
        function Find-Control([string]$Expected, $Type, [string]$Shortcut = '', [bool]$Enabled = $true) {
            $root = Assert-OwnWindow
            $condition = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty, $Type)
            $matches = @()
            foreach ($element in $root.FindAll([Windows.Automation.TreeScope]::Descendants, $condition)) {
                $v = $element.Current
                $label = [regex]::Replace($v.Name, '\s+', '')
                $shortcutNames = @(($Expected + $Shortcut), ($Expected + $Shortcut.Replace('Ctrl','Ctrl+')))
                if (!$v.IsOffscreen -and $v.IsEnabled -eq $Enabled -and (($label -ceq $Expected) -or ($Shortcut -and $label -cin $shortcutNames))) { $matches += $element }
            }
            if ($matches.Count -gt 1) { throw 'UIA_AMBIGUOUS_CONTROL' }
            if ($matches.Count -eq 1) { return $matches[0] }
            return $null
        }
        function Wait-Control([string]$Expected, $Type, [string]$Shortcut = '', [bool]$Enabled = $true) {
            do {
                $found = Find-Control $Expected $Type $Shortcut $Enabled
                if ($found) { return $found }
                Start-Sleep -Milliseconds 200
            } while ($timer.Elapsed.TotalSeconds -lt 75)
            throw 'UIA_BUSINESS_CONTROL_UNAVAILABLE'
        }
        $button = [Windows.Automation.ControlType]::Button
        $stage = 'UIA_HOME'
        $first = Wait-Control $new $button 'CtrlN'
        [void](Wait-Control $open $button 'CtrlO')
        [void](Wait-Control $center $button)
        [void](Wait-Control $empty ([Windows.Automation.ControlType]::Text))
        $checks.visibleMainWindow = $true; $checks.enabledBusinessEntries = $true; $checks.emptyExerciseCatalog = $true
        if ($env:SMOKE_WINDOW_TITLE) { $checks.expectedWindowTitle = $true }
        $stage = 'UIA_PROJECT_CENTER'
        (Wait-Control $center $button).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        [void](Wait-Control $center ([Windows.Automation.ControlType]::Text))
        $searchField = Wait-Control $centerSearch ([Windows.Automation.ControlType]::Edit)
        $searchValue = $searchField.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        if (![string]::IsNullOrEmpty($searchValue.Current.Value)) { throw 'EXERCISE_CENTER_NOT_EMPTY' }
        [void](Wait-Control $centerRefresh $button)
        [void](Wait-Control $centerEmpty ([Windows.Automation.ControlType]::Text))
        [void](Wait-Control $centerCount ([Windows.Automation.ControlType]::Text))
        $checks.projectCenterOpened = $true; $checks.emptyProjectCenter = $true
        (Wait-Control $centerClose $button).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        [void](Wait-Control $new $button 'CtrlN')
        [void](Wait-Control $empty ([Windows.Automation.ControlType]::Text))
        $checks.projectCenterReturnedToHome = $true
        $stage = 'UIA_NEW_PROJECT'
        $first = Wait-Control $new $button 'CtrlN'
        $first.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        $field = Wait-Control $name ([Windows.Automation.ControlType]::Edit)
        $value = $field.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        if (![string]::IsNullOrEmpty($value.Current.Value)) { throw 'EXERCISE_FORM_NOT_EMPTY' }
        [void](Wait-Control $folder $button)
        [void](Wait-Control $create $button '' $false)
        $checks.projectNameInput = $true; $checks.folderChoice = $true; $checks.createDisabledWithoutFolder = $true
        $stage = 'UIA_CANCEL_RETURN'
        (Wait-Control $cancel $button).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        [void](Wait-Control $new $button 'CtrlN')
        [void](Wait-Control $empty ([Windows.Automation.ControlType]::Text))
        $checks.cancelReturnedToHome = $true
        [pscustomobject]@{ complete = $true; stage = 'UIA_PASSED'; checks = $checks } | ConvertTo-Json -Depth 5 -Compress
        exit 0
    } catch {
        # Do not disclose window text, paths, exception strings or raw tree data.
        $code = if ($_.Exception.Message -cmatch '^[A-Z][A-Z0-9_]{2,79}$') { $_.Exception.Message } else { 'UIA_PROVIDER_UNAVAILABLE' }
        [pscustomobject]@{ complete = $false; stage = $stage; failureCode = $code; checks = $checks } | ConvertTo-Json -Depth 5 -Compress
        exit 1
    }
}

function Invoke-ReleaseSmoke([string]$InputZip, [string]$ExpectedSha, [bool]$StaticLoader, [string]$ExpectedWindowTitle = '', [string]$TrialSource = '') {
    $id = [guid]::NewGuid(); $root = $null; $package = $null; $app = $null; $worker = $null
    $stdout = $null; $stderr = $null; $uiOutput = $null; $uiError = $null; $appStarted = $false; $workerStarted = $false
    $result = [ordered]@{ format = 'release-smoke.v1'; complete = $false; stage = 'ARGUMENTS'; mode = $(if ($StaticLoader) {'msvc'} else {'gnu'}); exercise = $id.ToString('D'); checks = [ordered]@{} }
    try {
        $trialArgs = @{}
        if ($PSBoundParameters.ContainsKey('TrialSource')) {
            $result.format = 'development-smoke.v1'
            Assert-Smoke ($TrialSource -cmatch '\A[0-9a-f]{40}\z') 'DEVELOPMENT_SOURCE_REQUIRED'
            $result.sourceCommit = $TrialSource
            $trialArgs.TrialSource = $TrialSource
        }
        Assert-Smoke (![string]::IsNullOrWhiteSpace($InputZip) -and $ExpectedSha -cmatch '\A[0-9a-fA-F]{64}\z') 'ZIP_AND_SHA256_REQUIRED'
        $result.stage = 'WINDOWS_DESKTOP'
        Assert-Smoke ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT -and [Environment]::Is64BitProcess) 'WINDOWS_X64_REQUIRED'
        Assert-Smoke ([Environment]::UserInteractive -and [Diagnostics.Process]::GetCurrentProcess().SessionId -ne 0) 'INTERACTIVE_DESKTOP_REQUIRED'
        $result.stage = 'PACKAGE'
        $root = Join-Path ([IO.Path]::GetTempPath()) ('vss-release-smoke-' + $id.ToString('D'))
        Assert-Smoke (![IO.Directory]::Exists($root) -and ![IO.File]::Exists($root)) 'OUTPUT_ALREADY_EXISTS'
        [void][IO.Directory]::CreateDirectory($root)
        $package = Read-SmokePackage ([IO.Path]::GetFullPath($InputZip)) $ExpectedSha (Join-Path $root 'program with spaces') $StaticLoader @trialArgs
        $result.archiveSha256 = $package.ArchiveSha256; $result.exeSha256 = $package.ExeSha256
        if ($TrialSource) { $result.checks.developmentSource = $true }
        $result.checks.archiveHash = $true; $result.checks.exactMembers = $true; $result.checks.x64Gui = $true
        if (!$StaticLoader) { $result.checks.loaderHash = $true }
        $result.stage = 'VISIBLE_WINDOW'
        $info = New-SmokeStartInfo $package.ExePath ([IO.Path]::GetDirectoryName($package.ExePath)) $id
        $app = [Diagnostics.Process]::new(); $app.StartInfo = $info
        $appStarted = $app.Start(); Assert-Smoke $appStarted 'PROCESS_START_FAILED'
        $stdout = $app.StandardOutput.ReadToEndAsync(); $stderr = $app.StandardError.ReadToEndAsync()
        $ticks = $app.StartTime.ToUniversalTime().Ticks.ToString()
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            $app.Refresh(); Assert-Smoke (!$app.HasExited) 'PROCESS_EXITED_BEFORE_WINDOW'
            if ($app.MainWindowHandle -ne [IntPtr]::Zero) { break }
            Start-Sleep -Milliseconds 200
        } while ($timer.Elapsed.TotalSeconds -lt 40)
        Assert-Smoke ($app.MainWindowHandle -ne [IntPtr]::Zero) 'WINDOW_NOT_AVAILABLE'
        $result.processId = $app.Id
        $result.stage = 'UIA'
        $ui = [Diagnostics.ProcessStartInfo]::new()
        $ui.FileName = Join-Path ([Environment]::GetFolderPath('System')) 'WindowsPowerShell\v1.0\powershell.exe'
        $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($script:SmokeUiWorker.ToString()))
        $ui.Arguments = '-NoProfile -NonInteractive -STA -EncodedCommand ' + $encoded
        $ui.UseShellExecute = $false; $ui.CreateNoWindow = $true; $ui.RedirectStandardOutput = $true; $ui.RedirectStandardError = $true
        $ui.EnvironmentVariables['SMOKE_APP_PID'] = $app.Id.ToString(); $ui.EnvironmentVariables['SMOKE_APP_TICKS'] = $ticks
        $ui.EnvironmentVariables['SMOKE_APP_EXE'] = $package.ExePath
        $ui.EnvironmentVariables['SMOKE_WINDOW_TITLE'] = $ExpectedWindowTitle
        $worker = [Diagnostics.Process]::new(); $worker.StartInfo = $ui
        $workerStarted = $worker.Start(); Assert-Smoke $workerStarted 'UIA_WORKER_START_FAILED'
        $uiOutput = $worker.StandardOutput.ReadToEndAsync(); $uiError = $worker.StandardError.ReadToEndAsync()
        Assert-Smoke ($worker.WaitForExit(100000)) 'UIA_WATCHDOG_TIMEOUT'
        $payload = $uiOutput.Result | ConvertFrom-Json
        $result.uia = $payload
        Assert-Smoke ($worker.ExitCode -eq 0 -and $payload.complete -eq $true -and $payload.stage -ceq 'UIA_PASSED') 'UIA_NOT_PASSED'
        $result.stage = 'NORMAL_CLOSE'
        Assert-Smoke ($app.CloseMainWindow()) 'CLOSE_REQUEST_FAILED'
        Assert-Smoke ($app.WaitForExit(20000) -and $app.ExitCode -eq 0) 'NORMAL_EXIT_REQUIRED'
        $result.checks.normalExit = $true; $result.exitCode = $app.ExitCode
        $result.complete = $true; $result.stage = 'PASSED'
    } catch {
        # Deliberately omit exception text: it can contain local paths or UI data.
        $result.complete = $false
        $result.failureCode = if ($_.Exception.Message -cmatch '^[A-Z][A-Z0-9_]{2,79}$') { $_.Exception.Message } else { 'STAGE_FAILED' }
    } finally {
        try {
            # A provider cleanup failure must not skip cleanup of our own app.
            try {
                if ($workerStarted -and !$worker.HasExited) {
                    $worker.Kill()
                    Assert-Smoke ($worker.WaitForExit(5000)) 'UIA_WORKER_CLEANUP_TIMEOUT'
                }
            } catch { $result.complete = $false; $result.checks.cleanupFailed = $true }
            if ($appStarted) {
                if (!$app.HasExited) {
                    $result.complete = $false
                    try { [void]$app.CloseMainWindow() } catch { $result.checks.closeRequestFailed = $true }
                    if (!$app.WaitForExit(5000)) {
                        $app.Kill(); $result.checks.forcedCleanup = $true
                        Assert-Smoke ($app.WaitForExit(5000)) 'APP_CLEANUP_TIMEOUT'
                    }
                }
                if ($stderr -and $stderr.IsCompleted) {
                    $result.startupMarkers = @([regex]::Matches($stderr.Result, '(?m)^VSS_EXERCISE (builder|isolated-profile|window-build|window-built|startup-failed|runtime-unavailable|runtime [0-9.]{1,48})\r?$') | ForEach-Object { $_.Groups[1].Value })
                }
                if ($app.HasExited) { $result.exitCode = $app.ExitCode }
            }
        } catch { $result.complete = $false; $result.checks.cleanupFailed = $true }
        finally {
            if ($worker) { $worker.Dispose() }; if ($app) { $app.Dispose() }
            if ($package) { $package.ExeHandle.Dispose(); if ($package.DllHandle) { $package.DllHandle.Dispose() } }
        }
        if ($root) {
            try {
                [IO.File]::WriteAllText((Join-Path $root 'result.json'), ($result | ConvertTo-Json -Depth 7), [Text.UTF8Encoding]::new($false))
                Write-Host ('Evidence: %TEMP%/vss-release-smoke-' + $id.ToString('D') + '/result.json')
            } catch { $result.complete = $false; $result.stage = 'EVIDENCE_WRITE_FAILED' }
        }
        Write-Output ($result | ConvertTo-Json -Depth 7)
    }
    if ($result.complete) { return 0 }; return 1
}

if ($MyInvocation.InvocationName -ne '.') {
    # Omission selects the published layout. A blank trial variable is invalid.
    $trialArgs = @{}
    if ($PSBoundParameters.ContainsKey('DevelopmentSource')) { $trialArgs.TrialSource = $DevelopmentSource }
    $output = @(Invoke-ReleaseSmoke $ZipPath $Sha256 ([bool]$Msvc) $WindowTitle @trialArgs)
    # Preserve JSON stdout while using the final pipeline item as the exit code.
    if ($output.Count -gt 1) { $output[0..($output.Count-2)] | Write-Output }
    exit [int]$output[-1]
}
