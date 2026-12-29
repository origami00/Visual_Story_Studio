#Requires -Version 5.1
# Synthetic package/launch-argument tests only. No program or UI is launched.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
$source = Join-Path $PSScriptRoot 'release-smoke.ps1'
$tokens = $null; $parseErrors = $null
[void][Management.Automation.Language.Parser]::ParseFile($source, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count -ne 0) { throw 'SCRIPT_PARSE_FAILED' }
. $source
Add-Type -AssemblyName System.IO.Compression
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('release smoke unit ' + [guid]::NewGuid().ToString('D'))
[void][IO.Directory]::CreateDirectory($testRoot)
$script:passed = 0
function Check([bool]$Condition) { if (!$Condition) { throw 'SYNTHETIC_ASSERTION_FAILED' } }
function Test([scriptblock]$Body) { & $Body; $script:passed++ }
function Image([int]$Machine = 0x8664, [int]$Subsystem = 2) {
    $bytes = [byte[]]::new(512)
    [BitConverter]::GetBytes([uint16]0x5a4d).CopyTo($bytes, 0)
    [BitConverter]::GetBytes([uint32]0x80).CopyTo($bytes, 0x3c)
    [BitConverter]::GetBytes([uint32]0x00004550).CopyTo($bytes, 0x80)
    [BitConverter]::GetBytes([uint16]$Machine).CopyTo($bytes, 0x84)
    [BitConverter]::GetBytes([uint16]2).CopyTo($bytes, 0x96)
    [BitConverter]::GetBytes([uint16]0x20b).CopyTo($bytes, 0x98)
    [BitConverter]::GetBytes([uint16]$Subsystem).CopyTo($bytes, 0xdc)
    return ,$bytes
}
function Zip([object[]]$Names, [byte[]]$Exe = (Image), [string]$Special = '', [int]$NoticesSize = 0, [string]$Trial = '') {
    $path = Join-Path $testRoot ([guid]::NewGuid().ToString('D') + ' package.zip')
    $file = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    $archive = [IO.Compression.ZipArchive]::new($file, [IO.Compression.ZipArchiveMode]::Create, $true)
    try {
        foreach ($name in $Names) {
            $entry = $archive.CreateEntry($name)
            if ($Special -eq 'symlink' -and $name.EndsWith('README.txt')) { $entry.ExternalAttributes = -1577123840 }
            $payload = [Text.Encoding]::ASCII.GetBytes('synthetic')
            if ($name.EndsWith('.exe')) { $payload = $Exe }
            elseif ($Trial -and $name.EndsWith('README.txt')) {
                $label = -join @(@(0x6e90,0x7801,0x63d0,0x4ea4) | ForEach-Object { [char]$_ })
                $payload = [Text.Encoding]::UTF8.GetBytes([char]0xfeff + "Trial`r`n$label $Trial`r`n")
            }
            elseif ($Special -eq 'oversize' -and $name.EndsWith('README.txt')) { $payload = [byte[]]::new(2MB+1) }
            elseif ($Special -eq 'license-oversize' -and $name.EndsWith('LICENSE.txt')) { $payload = [byte[]]::new(2MB+1) }
            elseif ($NoticesSize -gt 0 -and $name.EndsWith('ThirdPartyNotices.txt')) { $payload = [byte[]]::new($NoticesSize) }
            $stream = $entry.Open()
            try { $stream.Write($payload, 0, $payload.Length) } finally { $stream.Dispose() }
        }
    } finally { $archive.Dispose(); $file.Dispose() }
    return $path
}
function Digest([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    try { return Get-SmokeHash $stream } finally { $stream.Dispose() }
}
function Reject([string]$Path, [string]$Code, [bool]$Static = $true, [string]$Hash = '', [string]$Trial = '') {
    if (!$Hash) { $Hash = Digest $Path }
    $destination = Join-Path $testRoot ([guid]::NewGuid().ToString('D'))
    $package = $null; $rejected = $false
    $trialArgs = @{}
    if ($PSBoundParameters.ContainsKey('Trial')) { $trialArgs.TrialSource = $Trial }
    try { $package = Read-SmokePackage $Path $Hash $destination $Static @trialArgs }
    catch { Check ($_.Exception.Message -ceq $Code); $rejected = $true }
    finally { if ($package) { $package.ExeHandle.Dispose(); if ($package.DllHandle) { $package.DllHandle.Dispose() } } }
    Check $rejected
    return $destination
}
$names = @('Visual Story Studio/Visual Story Studio.exe', 'Visual Story Studio/README.txt', 'Visual Story Studio/LICENSE.txt', 'Visual Story Studio/ThirdPartyNotices.txt')
$trialSource = '1234567890' + ('a' * 30)
$trialNames = @($names | ForEach-Object { $_.Replace('Studio/', 'Studio Development 1234567890/') })
try {
    Test {
        $path = Zip $trialNames -Trial $trialSource
        $package = Read-SmokePackage $path (Digest $path) (Join-Path $testRoot 'accepted trial') $true $trialSource
        try { Check ($package.ExeSha256 -cmatch '^[0-9a-f]{64}$') }
        finally { $package.ExeHandle.Dispose() }
    }
    Test { [void](Reject (Zip $trialNames -Trial $trialSource) 'PACKAGE_MEMBER_REJECTED') }
    Test { [void](Reject (Zip $names) 'PACKAGE_MEMBER_REJECTED' -Trial $trialSource) }
    Test { [void](Reject (Zip $trialNames) 'DEVELOPMENT_SOURCE_REQUIRED' -Trial '1234567890') }
    Test { [void](Reject (Zip $names) 'DEVELOPMENT_SOURCE_REQUIRED' -Trial '') }
    Test { [void](Reject (Zip $trialNames) 'DEVELOPMENT_SOURCE_REQUIRED' -Trial ($trialSource + "`n")) }
    Test { [void](Reject (Zip $trialNames) 'DEVELOPMENT_SOURCE_MISMATCH' -Trial $trialSource) }
    Test {
        $path = Zip $trialNames -Trial ('1234567890' + ('b' * 30))
        $destination = Reject $path 'DEVELOPMENT_SOURCE_MISMATCH' -Trial $trialSource
        Check (![IO.Directory]::Exists($destination))
    }
    Test {
        $path = Zip ($trialNames + 'Visual Story Studio Development 1234567890/WebView2Loader.dll') -Trial $trialSource
        [void](Reject $path 'LOADER_SHA256_MISMATCH' $false -Trial $trialSource)
    }
    Test {
        $destination = Reject (Zip $trialNames -Trial $trialSource) 'ARCHIVE_SHA256_MISMATCH' -Hash ('0'*64) -Trial $trialSource
        Check (![IO.Directory]::Exists($destination))
    }
    Test {
        # Missing inputs stop before desktop access on every platform.
        $result = @(Invoke-ReleaseSmoke '' '' $false '' $trialSource)
        $status = $result[0] | ConvertFrom-Json
        Check ($result[-1] -eq 1 -and !$status.complete -and $status.stage -ceq 'ARGUMENTS')
        Check ($status.format -ceq 'development-smoke.v1' -and $status.sourceCommit -ceq $trialSource)
        Check ($status.failureCode -ceq 'ZIP_AND_SHA256_REQUIRED')
        $official = @(Invoke-ReleaseSmoke '' '' $true)
        Check (($official[0] | ConvertFrom-Json).format -ceq 'release-smoke.v1')
    }
    Test {
        # An explicitly empty CI variable must never select the public flow.
        $result = @(Invoke-ReleaseSmoke '' '' $false '' '')
        $status = $result[0] | ConvertFrom-Json
        Check ($result[-1] -eq 1 -and !$status.complete -and $status.stage -ceq 'ARGUMENTS')
        Check ($status.format -ceq 'development-smoke.v1' -and $status.failureCode -ceq 'DEVELOPMENT_SOURCE_REQUIRED')
    }
    Test {
        $path = Zip $names
        $package = Read-SmokePackage $path ((Digest $path).ToUpperInvariant()) (Join-Path $testRoot 'accepted program with spaces') $true
        try {
            Check ($package.ExePath -ceq (Join-Path (Join-Path $testRoot 'accepted program with spaces') 'Visual Story Studio.exe'))
            Check ($null -eq $package.DllHandle)
            Check ($package.ExeSha256 -cmatch '^[a-f0-9]{64}$')
        } finally { $package.ExeHandle.Dispose() }
    }
    Test { [void](Reject (Zip $names) 'PACKAGE_MEMBER_COUNT' $false) }
    Test { [void](Reject (Zip ($names + 'Visual Story Studio/WebView2Loader.dll')) 'PACKAGE_MEMBER_COUNT') }
    Test { [void](Reject (Zip ($names + 'Visual Story Studio/WebView2Loader.dll')) 'LOADER_SHA256_MISMATCH' $false) }
    Test { [void](Reject (Zip ($names + 'Visual Story Studio/')) 'PACKAGE_MEMBER_COUNT') }
    Test { [void](Reject (Zip @($names[0],$names[1],$names[1],$names[3])) 'PACKAGE_DUPLICATE_MEMBER') }
    Test { [void](Reject (Zip @($names[0],$names[1],'Visual Story Studio/../LICENSE.txt',$names[3])) 'PACKAGE_MEMBER_REJECTED') }
    Test { [void](Reject (Zip @($names[0],$names[1],'Visual Story Studio/license.txt',$names[3])) 'PACKAGE_MEMBER_REJECTED') }
    Test { [void](Reject (Zip $names (Image) 'symlink') 'PACKAGE_NONREGULAR_MEMBER') }
    Test { [void](Reject (Zip $names (Image) 'oversize') 'PACKAGE_MEMBER_SIZE') }
    Test { [void](Reject (Zip $names (Image) 'license-oversize') 'PACKAGE_MEMBER_SIZE') }
    foreach ($noticesSize in @(2156824, 10MB)) {
        Test {
            $path = Zip $names (Image) '' $noticesSize
            $destination = Join-Path $testRoot ([guid]::NewGuid().ToString('D'))
            $package = Read-SmokePackage $path (Digest $path) $destination $true
            try {
                Check (([IO.FileInfo]::new((Join-Path $destination 'ThirdPartyNotices.txt'))).Length -eq $noticesSize)
            } finally { $package.ExeHandle.Dispose() }
        }
    }
    Test { [void](Reject (Zip $names (Image) '' (10MB+1)) 'PACKAGE_MEMBER_SIZE') }
    Test {
        $destination = Reject (Zip $names) 'ARCHIVE_SHA256_MISMATCH' $true ('0'*64)
        Check (![IO.Directory]::Exists($destination))
    }
    Test { [void](Reject (Zip $names (Image 0x14c)) 'PACKAGE_X64_REQUIRED') }
    Test { [void](Reject (Zip $names (Image 0x8664 3)) 'PACKAGE_GUI_REQUIRED') }
    Test {
        $path = Zip $names
        $failed = $false
        try { [void](Read-SmokePackage $path '' (Join-Path $testRoot 'missing hash') $true) } catch { $failed = $_.Exception.Message -ceq 'ARCHIVE_SHA256_REQUIRED' }
        Check $failed
    }
    Test {
        $old = $env:WEBVIEW2_USER_DATA_FOLDER
        $oldCatalog = $env:VSS_CATALOG_EXERCISE
        try {
            $env:WEBVIEW2_USER_DATA_FOLDER = 'synthetic inherited profile'
            $id = [guid]::NewGuid()
            $env:VSS_CATALOG_EXERCISE = $id.ToString('D')
            $exe = Join-Path $testRoot 'application with spaces.exe'
            $info = New-SmokeStartInfo $exe $testRoot $id
            Check ($info.FileName -ceq $exe -and $info.WorkingDirectory -ceq $testRoot)
            Check ($info.Arguments -ceq ('--exercise=' + $id.ToString('D')) -and !$info.UseShellExecute)
            Check (!$info.EnvironmentVariables.ContainsKey('WEBVIEW2_USER_DATA_FOLDER'))
            Check (!$info.EnvironmentVariables.ContainsKey('VSS_CATALOG_EXERCISE'))
            Check ($info.EnvironmentVariables['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] -ceq '--force-renderer-accessibility')
            Check ($env:WEBVIEW2_USER_DATA_FOLDER -ceq 'synthetic inherited profile')
        } finally { $env:WEBVIEW2_USER_DATA_FOLDER = $old; $env:VSS_CATALOG_EXERCISE = $oldCatalog }
    }
    Test {
        $entry = Join-Path $PSScriptRoot 'release-smoke-0.1.0.ps1'
        [void][Management.Automation.Language.Parser]::ParseFile($entry, [ref]$tokens, [ref]$parseErrors)
        Check ($parseErrors.Count -eq 0)
        . $entry
        $release = Get-SmokeRelease010
        Check ($release.FileName -ceq 'Visual-Story-Studio-0.1.0-Windows-x64.zip')
        Check ($release.Sha256 -ceq '876e22ed91ba385930bf30e0d6bc0421adc7aa904f25c257581b49501fcef8eb' -and $release.Msvc)
        Check ($release.WindowTitle -ceq ('Visual Story Studio ' + [char]0xb7 + ' ' + (-join @(@(0x5199,0x4f5c,0x5de5,0x4f5c,0x53f0) | ForEach-Object { [char]$_ }))))
        # Even a structurally valid synthetic ZIP cannot acquire the release pin.
        [void](Reject (Zip $names) 'ARCHIVE_SHA256_MISMATCH' $true $release.Sha256)
    }
    Test {
        . (Join-Path $PSScriptRoot 'release-smoke-0.1.0.ps1')
        $original = (Get-Item Function:Invoke-ReleaseSmoke).ScriptBlock
        try {
            # Capture dispatch only. This replacement never starts a process.
            function Invoke-ReleaseSmoke([string]$InputZip, [string]$ExpectedSha, [bool]$StaticLoader, [string]$ExpectedWindowTitle) {
                $script:dispatch = @($InputZip, $ExpectedSha, $StaticLoader, $ExpectedWindowTitle)
                return 0
            }
            $local = Join-Path $testRoot 'renamed release with spaces.zip'
            Check ((Invoke-SmokeRelease010 $local) -eq 0)
            Check ($script:dispatch[0] -ceq $local -and $script:dispatch[1] -ceq (Get-SmokeRelease010).Sha256)
            Check ($script:dispatch[2] -eq $true -and $script:dispatch[3] -ceq (Get-SmokeRelease010).WindowTitle)
            Check ((Invoke-SmokeRelease010) -eq 0)
            Check ($script:dispatch[0] -ceq (Join-Path $PSScriptRoot (Get-SmokeRelease010).FileName))
        } finally { Set-Item Function:Invoke-ReleaseSmoke $original }
    }
    Write-Output ('Passed ' + $script:passed + ' synthetic package/argument checks; no EXE or UI was launched.')
} finally {
    # This directory was created by this script and contains only fake packages.
    Remove-Item -LiteralPath $testRoot -Recurse -Force
}
