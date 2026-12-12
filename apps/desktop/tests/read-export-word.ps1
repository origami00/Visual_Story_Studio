#requires -Version 7.0
param([Parameter(Mandatory=$true)][string]$Manifest, [ValidatePattern('^[a-zA-Z0-9-]*
# Read-only consumer verification, never run against a real project.
# First save verify-export.py stdout as export-verification.json beside Manifest.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class VssExportWordWindow {
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
}
'@
$word = $null
$document = $null
$owned = $false
$openedPid = $null
$reportPath = $null
$report = [ordered]@{schema=1; complete=$false; reader='Microsoft Word COM'; files=@(); error=$null}
function Assert-That([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}
function Release-Com($Object) {
    if ($null -ne $Object -and [Runtime.InteropServices.Marshal]::IsComObject($Object)) {
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($Object)
    }
}
function Assert-OrdinaryPath([string]$Path, [bool]$File) {
    $item = Get-Item -LiteralPath $Path -Force
    Assert-That (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) 'Reparse point forbidden'
    $parent = if ($item.PSIsContainer) { $item.Parent } else { $item.Directory }
    while ($null -ne $parent) {
        Assert-That (($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) 'Reparse ancestor forbidden'
        $parent = $parent.Parent
    }
    if ($File) {
        Assert-That (-not $item.PSIsContainer) 'Expected ordinary file'
        # fsutil is deliberately not required: GetFileInformationByHandle below checks links.
        $stream = [IO.File]::Open($Path, 'Open', 'Read', 'Read')
        try {
            $info = New-Object VssWordFileInfo+BY_HANDLE_FILE_INFORMATION
            Assert-That ([VssWordFileInfo]::GetFileInformationByHandle($stream.SafeFileHandle, [ref]$info)) 'Cannot inspect file links'
            Assert-That ($info.NumberOfLinks -eq 1) 'Hard-linked file forbidden'
        } finally { $stream.Dispose() }
    }
}
Add-Type @'
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class VssWordFileInfo {
 [StructLayout(LayoutKind.Sequential)] public struct BY_HANDLE_FILE_INFORMATION {
  public uint Attributes; public System.Runtime.InteropServices.ComTypes.FILETIME CreationTime;
  public System.Runtime.InteropServices.ComTypes.FILETIME LastAccessTime;
  public System.Runtime.InteropServices.ComTypes.FILETIME LastWriteTime;
  public uint VolumeSerialNumber, FileSizeHigh, FileSizeLow, NumberOfLinks, FileIndexHigh, FileIndexLow;
 }
 [DllImport("kernel32.dll", SetLastError=true)] public static extern bool GetFileInformationByHandle(SafeFileHandle file, out BY_HANDLE_FILE_INFORMATION info);
}
'@
function Source-Prose([string]$Text, $Options) {
    $parts = [regex]::Split($Text, '(\r\n|\r|\n)')
    for ($i=0; $i -lt $parts.Length; $i+=2) {
        if ($Options.indent -and $parts[$i].Length -gt 0 -and -not [char]::IsWhiteSpace($parts[$i][0])) { $parts[$i] = '　　' + $parts[$i] }
    }
    return [string]::Concat($parts)
}
function Expected-Paragraphs($Work, $Chapters, $Options) {
    $expected = [Collections.Generic.List[object]]::new()
    if ($Options.includeWork) { $expected.Add(@{text=([regex]::Replace($Work, '\r\n|\r|\n', [string][char]11)); level=1}) }
    for ($i=0; $i -lt $Chapters.Count; $i++) {
        if ($i -gt 0 -and $Options.separation -in @('blank','rule')) { $expected.Add(@{text='';level=10}) }
        if ($Options.includeChapter) {
            $expected.Add(@{text=([regex]::Replace($Chapters[$i].title, '\r\n|\r|\n', [string][char]11));level=$(if ($Options.includeWork) {2} else {1})})
        }
        $source = Source-Prose $Chapters[$i].text $Options
        foreach ($line in [regex]::Split($source, '\r\n|\r|\n')) { $expected.Add(@{text=$line;level=10}) }
    }
    return ,$expected
}
try {
    Assert-That ($env:OS -eq 'Windows_NT') 'Windows required'
    $manifestPath = [IO.Path]::GetFullPath($Manifest)
    Assert-That ($manifestPath -notlike '*:*:*' -and -not $manifestPath.StartsWith('\\')) 'Local path required; streams forbidden'
    Assert-OrdinaryPath $manifestPath $true
    $root = [IO.Path]::GetDirectoryName($manifestPath)
    Assert-That ((Split-Path -Leaf $root) -match '^vss-writing-([0-9a-f-]{36})$') 'Fresh isolated UUID evidence directory required'
    $directoryExercise = $Matches[1]
    $m = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-That ($m.schema -eq 1 -and $m.exercise -ceq $directoryExercise) 'Manifest exercise mismatch'
    [void][guid]::ParseExact($m.exercise, 'D')
    $report.exercise = $m.exercise
    foreach ($name in @('results.json','export-verification.json')) { Assert-OrdinaryPath (Join-Path $root $name) $true }
    $ui = Get-Content -LiteralPath (Join-Path $root 'results.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $parsed = Get-Content -LiteralPath (Join-Path $root 'export-verification.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-That ($ui.complete -eq $true -and $ui.exercise -ceq $m.exercise -and $ui.mode -in @('export','export-scale')) 'UI export exercise incomplete'
    Assert-That ($parsed.complete -eq $true -and $parsed.uiRunComplete -eq $true -and $parsed.exercise -ceq $m.exercise -and $parsed.exeSha256 -ceq $ui.exeSha256) 'Independent parser verification required'
    $reportPath = Join-Path $root ('word-export-verification' + $RunSuffix + '.json')
    Assert-That (-not (Test-Path -LiteralPath $reportPath)) 'Refuse overwriting existing Word evidence'
    $queue = [Collections.Generic.List[object]]::new()
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    foreach ($case in $m.cases) {
        if ($case.options.format -ne 'docx') { continue }
        Assert-That (@($parsed.cases | Where-Object { $_.name -ceq $case.name -and $_.valid -eq $true }).Count -eq 1) 'DOCX case not independently verified'
        Assert-That ($case.files.Count -eq $(if ($case.options.split) {$case.chapters.Count} else {1})) 'DOCX file count mismatch'
        for ($index=0; $index -lt $case.files.Count; $index++) {
            $entry = $case.files[$index]
            Assert-That ($entry.path -cmatch '^副本/[^\\:]+\.docx$' -and @($entry.path.Split('/') | Where-Object {$_ -in @('','.','..')}).Count -eq 0) 'Invalid DOCX path'
            Assert-That ($seen.Add($entry.path)) 'Duplicate DOCX path'
            $path = Join-Path $root ($entry.path.Replace('/', [IO.Path]::DirectorySeparatorChar))
            Assert-OrdinaryPath $path $true
            Assert-That ((Get-Item -LiteralPath $path).Length -eq $entry.bytes -and (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ceq $entry.sha256) 'DOCX checksum mismatch'
            $zip = [IO.Compression.ZipFile]::OpenRead($path)
            try {
                foreach ($part in $zip.Entries) {
                    Assert-That ($part.FullName -notmatch '(?i)(vba|activex|embeddings|oleobject)') 'Active DOCX part forbidden'
                    if ($part.FullName.EndsWith('.rels') -or $part.FullName.EndsWith('.xml')) {
                        $reader = [IO.StreamReader]::new($part.Open())
                        try { $rels = $reader.ReadToEnd() } finally { $reader.Dispose() }
                        Assert-That ($rels -notmatch '(?i)(<!DOCTYPE|<!ENTITY|TargetMode\s*=\s*["'']External["'']|<(?:\w+:)?(?:instrText|fldSimple)\b)') 'External/active DOCX XML forbidden'
                    }
                }
            } finally { $zip.Dispose() }
            $chapters = if ($case.options.split) { @($case.chapters[$index]) } else { @($case.chapters) }
            $queue.Add(@{path=$path; relative=$entry.path; sha256=$entry.sha256; expected=(Expected-Paragraphs $m.work $chapters $case.options)})
        }
    }
    Assert-That ($queue.Count -gt 0) 'No DOCX evidence'
    Assert-That (@(Get-Process WINWORD -ErrorAction SilentlyContinue).Count -eq 0) 'Existing Word instance: safe isolation unavailable'
    $started = Get-Date
    $type = [type]::GetTypeFromProgID('Word.Application', $true)
    $word = [Activator]::CreateInstance($type)
    # Word does not expose Application.Hwnd in every build. Before the first
    # document is opened, check for exactly one newly created automation server.
    $fresh = @(Get-Process -Name WINWORD -ErrorAction SilentlyContinue)
    Assert-That ($fresh.Count -eq 1) 'Ambiguous Word automation process'
    $process = $fresh[0]
    $wordProcessId = $process.Id
    $instance = Get-CimInstance Win32_Process -Filter "ProcessId=$wordProcessId"
    Assert-That ($instance.CommandLine -match '(?i)(/automation|-embedding|/embedding|/a +/n)' -and
        $instance.ExecutablePath -eq $process.Path) 'Unverified Word automation process'
    Assert-That ($process.ProcessName -eq 'WINWORD' -and $process.StartTime -ge $started.AddSeconds(-1) -and @(Get-Process WINWORD).Count -eq 1) 'Cannot establish dedicated Word process'
    $owned = $true
    $openedPid = $wordProcessId
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3 # msoAutomationSecurityForceDisable
    foreach ($item in $queue) {
        # Hold deny-write/delete share through Word open/read to bind checks to the file.
        $pin = [IO.File]::Open($item.path, 'Open', 'Read', 'Read')
        try {
            $sha = [Security.Cryptography.SHA256]::Create()
            try { $actualHash = [BitConverter]::ToString($sha.ComputeHash($pin)).Replace('-','').ToLowerInvariant() } finally { $sha.Dispose() }
            Assert-That ($actualHash -ceq $item.sha256) 'DOCX changed before Word read'
            $documents = $word.Documents
            try {
                # ConfirmConversions=false, ReadOnly=true, AddToRecentFiles=false,
                # Visible=false, OpenAndRepair=false, NoEncodingDialog=true.
                $document = $documents.Open($item.path, $false, $true, $false, '', '', $false, '', '', 0, 0, $false, $false, 0, $true)
            } finally { Release-Com $documents }
            Assert-That ($document.ReadOnly -and -not $document.HasVBProject) 'Document not macro-free read-only'
            [uint32]$windowPid = 0
            $activeWindow = $document.ActiveWindow
            try {
                [void][VssExportWordWindow]::GetWindowThreadProcessId([IntPtr]$activeWindow.Hwnd, [ref]$windowPid)
                Assert-That ($windowPid -eq $wordProcessId) 'Unexpected document window owner'
            } finally { Release-Com $activeWindow }
            $paragraphs = $document.Paragraphs
            $observed = [Collections.Generic.List[object]]::new()
            try {
                Assert-That ($paragraphs.Count -eq $item.expected.Count) 'Word paragraph count mismatch'
                for ($i=1; $i -le $paragraphs.Count; $i++) {
                    $p = $paragraphs.Item($i)
                    $range = $null; $font = $null
                    try {
                        $range = $p.Range
                        $text = [string]$range.Text
                        Assert-That ($text.EndsWith("`r")) 'Word paragraph terminator missing'
                        $text = $text.Substring(0, $text.Length-1)
                        $expected = $item.expected[$i-1]
                        Assert-That ($text -ceq $expected.text -and [int]$p.OutlineLevel -eq $expected.level) ('Word text/heading mismatch at paragraph ' + $i)
                        $font = $range.Font
                        $observed.Add([ordered]@{index=$i; outline=[int]$p.OutlineLevel; text=$text; font=[string]$font.Name; eastAsianFont=[string]$font.NameFarEast; size=[double]$font.Size})
                        $expectedSize = switch ($expected.level) {1 {20} 2 {16} default {12}}
                        $eastAsian = if ($expected.level -eq 10) {@('宋体','SimSun')} else {@('黑体','SimHei')}
                        Assert-That ($font.Size -eq $expectedSize -and [string]$font.Name -eq 'Calibri' -and [string]$font.NameFarEast -in $eastAsian) ('Word font/size mismatch at paragraph '+$i+' '+$font.Name+' '+$font.NameFarEast+' '+$font.Size)
                    } finally { Release-Com $font; Release-Com $range; Release-Com $p }
                }
            } finally { Release-Com $paragraphs }
            $document.Repaginate()
            $pages = $document.ComputeStatistics(2, $false)
            Assert-That ($pages -ge 1) 'Word pagination failed'
            $report.files += [ordered]@{path=$item.relative; sha256=$item.sha256; pages=$pages; paragraphs=$observed; valid=$true}
        } finally {
            try {
                if ($null -ne $document) {
                    try { $document.Close(0) } finally { Release-Com $document; $document=$null }
                }
            } finally { $pin.Dispose() }
        }
    }
    $report.complete = $true
} catch {
    $report.error = $_.Exception.Message
    $report.line = $_.InvocationInfo.ScriptLineNumber
} finally {
    if ($null -ne $document) { try { $document.Close(0) } catch {}; Release-Com $document }
    if ($null -ne $word) {
        if ($owned) { try { $word.Quit(0) } catch {} }
        Release-Com $word
    }
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
    $report.wordProcessId = $openedPid
    $json = $report | ConvertTo-Json -Depth 20
    if ($null -ne $reportPath -and -not (Test-Path -LiteralPath $reportPath)) {
        $stream = [IO.File]::Open($reportPath, 'CreateNew', 'Write', 'None')
        try { $bytes=[Text.UTF8Encoding]::new($false).GetBytes($json); $stream.Write($bytes,0,$bytes.Length); $stream.Flush($true) } finally { $stream.Dispose() }
    }
    Write-Output $json
}
if (-not $report.complete) { exit 1 }
)][string]$RunSuffix='')
# Read-only consumer verification, never run against a real project.
# First save verify-export.py stdout as export-verification.json beside Manifest.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class VssExportWordWindow {
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
}
'@
$word = $null
$document = $null
$owned = $false
$openedPid = $null
$reportPath = $null
$report = [ordered]@{schema=1; complete=$false; reader='Microsoft Word COM'; files=@(); error=$null}
function Assert-That([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}
function Release-Com($Object) {
    if ($null -ne $Object -and [Runtime.InteropServices.Marshal]::IsComObject($Object)) {
        [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($Object)
    }
}
function Assert-OrdinaryPath([string]$Path, [bool]$File) {
    $item = Get-Item -LiteralPath $Path -Force
    Assert-That (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) 'Reparse point forbidden'
    $parent = if ($item.PSIsContainer) { $item.Parent } else { $item.Directory }
    while ($null -ne $parent) {
        Assert-That (($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) -eq 0) 'Reparse ancestor forbidden'
        $parent = $parent.Parent
    }
    if ($File) {
        Assert-That (-not $item.PSIsContainer) 'Expected ordinary file'
        # fsutil is deliberately not required: GetFileInformationByHandle below checks links.
        $stream = [IO.File]::Open($Path, 'Open', 'Read', 'Read')
        try {
            $info = New-Object VssWordFileInfo+BY_HANDLE_FILE_INFORMATION
            Assert-That ([VssWordFileInfo]::GetFileInformationByHandle($stream.SafeFileHandle, [ref]$info)) 'Cannot inspect file links'
            Assert-That ($info.NumberOfLinks -eq 1) 'Hard-linked file forbidden'
        } finally { $stream.Dispose() }
    }
}
Add-Type @'
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class VssWordFileInfo {
 [StructLayout(LayoutKind.Sequential)] public struct BY_HANDLE_FILE_INFORMATION {
  public uint Attributes; public System.Runtime.InteropServices.ComTypes.FILETIME CreationTime;
  public System.Runtime.InteropServices.ComTypes.FILETIME LastAccessTime;
  public System.Runtime.InteropServices.ComTypes.FILETIME LastWriteTime;
  public uint VolumeSerialNumber, FileSizeHigh, FileSizeLow, NumberOfLinks, FileIndexHigh, FileIndexLow;
 }
 [DllImport("kernel32.dll", SetLastError=true)] public static extern bool GetFileInformationByHandle(SafeFileHandle file, out BY_HANDLE_FILE_INFORMATION info);
}
'@
function Source-Prose([string]$Text, $Options) {
    $parts = [regex]::Split($Text, '(\r\n|\r|\n)')
    for ($i=0; $i -lt $parts.Length; $i+=2) {
        if ($Options.indent -and $parts[$i].Length -gt 0 -and -not [char]::IsWhiteSpace($parts[$i][0])) { $parts[$i] = '　　' + $parts[$i] }
    }
    return [string]::Concat($parts)
}
function Expected-Paragraphs($Work, $Chapters, $Options) {
    $expected = [Collections.Generic.List[object]]::new()
    if ($Options.includeWork) { $expected.Add(@{text=([regex]::Replace($Work, '\r\n|\r|\n', [string][char]11)); level=1}) }
    for ($i=0; $i -lt $Chapters.Count; $i++) {
        if ($i -gt 0 -and $Options.separation -in @('blank','rule')) { $expected.Add(@{text='';level=10}) }
        if ($Options.includeChapter) {
            $expected.Add(@{text=([regex]::Replace($Chapters[$i].title, '\r\n|\r|\n', [string][char]11));level=$(if ($Options.includeWork) {2} else {1})})
        }
        $source = Source-Prose $Chapters[$i].text $Options
        foreach ($line in [regex]::Split($source, '\r\n|\r|\n')) { $expected.Add(@{text=$line;level=10}) }
    }
    return ,$expected
}
try {
    Assert-That ($env:OS -eq 'Windows_NT') 'Windows required'
    $manifestPath = [IO.Path]::GetFullPath($Manifest)
    Assert-That ($manifestPath -notlike '*:*:*' -and -not $manifestPath.StartsWith('\\')) 'Local path required; streams forbidden'
    Assert-OrdinaryPath $manifestPath $true
    $root = [IO.Path]::GetDirectoryName($manifestPath)
    Assert-That ((Split-Path -Leaf $root) -match '^vss-writing-([0-9a-f-]{36})$') 'Fresh isolated UUID evidence directory required'
    $directoryExercise = $Matches[1]
    $m = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-That ($m.schema -eq 1 -and $m.exercise -ceq $directoryExercise) 'Manifest exercise mismatch'
    [void][guid]::ParseExact($m.exercise, 'D')
    $report.exercise = $m.exercise
    foreach ($name in @('results.json','export-verification.json')) { Assert-OrdinaryPath (Join-Path $root $name) $true }
    $ui = Get-Content -LiteralPath (Join-Path $root 'results.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $parsed = Get-Content -LiteralPath (Join-Path $root 'export-verification.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    Assert-That ($ui.complete -eq $true -and $ui.exercise -ceq $m.exercise -and $ui.mode -in @('export','export-scale')) 'UI export exercise incomplete'
    Assert-That ($parsed.complete -eq $true -and $parsed.uiRunComplete -eq $true -and $parsed.exercise -ceq $m.exercise -and $parsed.exeSha256 -ceq $ui.exeSha256) 'Independent parser verification required'
    $reportPath = Join-Path $root 'word-export-verification.json'
    Assert-That (-not (Test-Path -LiteralPath $reportPath)) 'Refuse overwriting existing Word evidence'
    $queue = [Collections.Generic.List[object]]::new()
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    foreach ($case in $m.cases) {
        if ($case.options.format -ne 'docx') { continue }
        Assert-That (@($parsed.cases | Where-Object { $_.name -ceq $case.name -and $_.valid -eq $true }).Count -eq 1) 'DOCX case not independently verified'
        Assert-That ($case.files.Count -eq $(if ($case.options.split) {$case.chapters.Count} else {1})) 'DOCX file count mismatch'
        for ($index=0; $index -lt $case.files.Count; $index++) {
            $entry = $case.files[$index]
            Assert-That ($entry.path -cmatch '^副本/[^\\:]+\.docx$' -and @($entry.path.Split('/') | Where-Object {$_ -in @('','.','..')}).Count -eq 0) 'Invalid DOCX path'
            Assert-That ($seen.Add($entry.path)) 'Duplicate DOCX path'
            $path = Join-Path $root ($entry.path.Replace('/', [IO.Path]::DirectorySeparatorChar))
            Assert-OrdinaryPath $path $true
            Assert-That ((Get-Item -LiteralPath $path).Length -eq $entry.bytes -and (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ceq $entry.sha256) 'DOCX checksum mismatch'
            $zip = [IO.Compression.ZipFile]::OpenRead($path)
            try {
                foreach ($part in $zip.Entries) {
                    Assert-That ($part.FullName -notmatch '(?i)(vba|activex|embeddings|oleobject)') 'Active DOCX part forbidden'
                    if ($part.FullName.EndsWith('.rels') -or $part.FullName.EndsWith('.xml')) {
                        $reader = [IO.StreamReader]::new($part.Open())
                        try { $rels = $reader.ReadToEnd() } finally { $reader.Dispose() }
                        Assert-That ($rels -notmatch '(?i)(<!DOCTYPE|<!ENTITY|TargetMode\s*=\s*["'']External["'']|<(?:\w+:)?(?:instrText|fldSimple)\b)') 'External/active DOCX XML forbidden'
                    }
                }
            } finally { $zip.Dispose() }
            $chapters = if ($case.options.split) { @($case.chapters[$index]) } else { @($case.chapters) }
            $queue.Add(@{path=$path; relative=$entry.path; sha256=$entry.sha256; expected=(Expected-Paragraphs $m.work $chapters $case.options)})
        }
    }
    Assert-That ($queue.Count -gt 0) 'No DOCX evidence'
    Assert-That (@(Get-Process WINWORD -ErrorAction SilentlyContinue).Count -eq 0) 'Existing Word instance: safe isolation unavailable'
    $started = Get-Date
    $type = [type]::GetTypeFromProgID('Word.Application', $true)
    $word = [Activator]::CreateInstance($type)
    # Word does not expose Application.Hwnd in every build. Before the first
    # document is opened, check for exactly one newly created automation server.
    $fresh = @(Get-Process -Name WINWORD -ErrorAction SilentlyContinue)
    Assert-That ($fresh.Count -eq 1) 'Ambiguous Word automation process'
    $process = $fresh[0]
    $wordProcessId = $process.Id
    $instance = Get-CimInstance Win32_Process -Filter "ProcessId=$wordProcessId"
    Assert-That ($instance.CommandLine -match '(?i)(/automation|-embedding|/embedding|/a +/n)' -and
        $instance.ExecutablePath -eq $process.Path) 'Unverified Word automation process'
    Assert-That ($process.ProcessName -eq 'WINWORD' -and $process.StartTime -ge $started.AddSeconds(-1) -and @(Get-Process WINWORD).Count -eq 1) 'Cannot establish dedicated Word process'
    $owned = $true
    $openedPid = $wordProcessId
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.AutomationSecurity = 3 # msoAutomationSecurityForceDisable
    foreach ($item in $queue) {
        # Hold deny-write/delete share through Word open/read to bind checks to the file.
        $pin = [IO.File]::Open($item.path, 'Open', 'Read', 'Read')
        try {
            $sha = [Security.Cryptography.SHA256]::Create()
            try { $actualHash = [BitConverter]::ToString($sha.ComputeHash($pin)).Replace('-','').ToLowerInvariant() } finally { $sha.Dispose() }
            Assert-That ($actualHash -ceq $item.sha256) 'DOCX changed before Word read'
            $documents = $word.Documents
            try {
                # ConfirmConversions=false, ReadOnly=true, AddToRecentFiles=false,
                # Visible=false, OpenAndRepair=false, NoEncodingDialog=true.
                $document = $documents.Open($item.path, $false, $true, $false, '', '', $false, '', '', 0, 0, $false, $false, 0, $true)
            } finally { Release-Com $documents }
            Assert-That ($document.ReadOnly -and -not $document.HasVBProject) 'Document not macro-free read-only'
            [uint32]$windowPid = 0
            $activeWindow = $document.ActiveWindow
            try {
                [void][VssExportWordWindow]::GetWindowThreadProcessId([IntPtr]$activeWindow.Hwnd, [ref]$windowPid)
                Assert-That ($windowPid -eq $wordProcessId) 'Unexpected document window owner'
            } finally { Release-Com $activeWindow }
            $paragraphs = $document.Paragraphs
            $observed = @()
            try {
                Assert-That ($paragraphs.Count -eq $item.expected.Count) 'Word paragraph count mismatch'
                for ($i=1; $i -le $paragraphs.Count; $i++) {
                    $p = $paragraphs.Item($i)
                    $range = $null; $font = $null
                    try {
                        $range = $p.Range
                        $text = [string]$range.Text
                        Assert-That ($text.EndsWith("`r")) 'Word paragraph terminator missing'
                        $text = $text.Substring(0, $text.Length-1)
                        $expected = $item.expected[$i-1]
                        Assert-That ($text -ceq $expected.text -and [int]$p.OutlineLevel -eq $expected.level) ('Word text/heading mismatch at paragraph ' + $i)
                        $font = $range.Font
                        $observed += [ordered]@{index=$i; outline=[int]$p.OutlineLevel; text=$text; font=[string]$font.Name; eastAsianFont=[string]$font.NameFarEast; size=[double]$font.Size}
                        $expectedSize = switch ($expected.level) {1 {20} 2 {16} default {12}}
                        $eastAsian = if ($expected.level -eq 10) {@('宋体','SimSun')} else {@('黑体','SimHei')}
                        Assert-That ($font.Size -eq $expectedSize -and [string]$font.Name -eq 'Calibri' -and [string]$font.NameFarEast -in $eastAsian) 'Word font/size mismatch'
                    } finally { Release-Com $font; Release-Com $range; Release-Com $p }
                }
            } finally { Release-Com $paragraphs }
            $document.Repaginate()
            $pages = $document.ComputeStatistics(2, $false)
            Assert-That ($pages -ge 1) 'Word pagination failed'
            $report.files += [ordered]@{path=$item.relative; sha256=$item.sha256; pages=$pages; paragraphs=$observed; valid=$true}
        } finally {
            try {
                if ($null -ne $document) {
                    try { $document.Close(0) } finally { Release-Com $document; $document=$null }
                }
            } finally { $pin.Dispose() }
        }
    }
    $report.complete = $true
} catch {
    $report.error = $_.Exception.Message
} finally {
    if ($null -ne $document) { try { $document.Close(0) } catch {}; Release-Com $document }
    if ($null -ne $word) {
        if ($owned) { try { $word.Quit(0) } catch {} }
        Release-Com $word
    }
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
    $report.wordProcessId = $openedPid
    $json = $report | ConvertTo-Json -Depth 20
    if ($null -ne $reportPath -and -not (Test-Path -LiteralPath $reportPath)) {
        $stream = [IO.File]::Open($reportPath, 'CreateNew', 'Write', 'None')
        try { $bytes=[Text.UTF8Encoding]::new($false).GetBytes($json); $stream.Write($bytes,0,$bytes.Length); $stream.Flush($true) } finally { $stream.Dispose() }
    }
    Write-Output $json
}
if (-not $report.complete) { exit 1 }
