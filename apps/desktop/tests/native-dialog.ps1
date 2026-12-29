# Windows PowerShell 5.1. The caller creates a fresh VSS_NATIVE_TEST_ROOT per run.
param(
    [Parameter(Mandatory)][ValidateRange(1,2147483647)][int]$AppPid,
    [Parameter(Mandatory)][guid]$Exercise,
    [Parameter(Mandatory)][ValidateSet('folder','cancel','close','identify','manuscript')][string]$Action,
    [string]$ManuscriptName,
    [switch]$AwaitInput,
    [string]$Folder,
    [string]$Title,
    [ValidateRange(1,65535)][int]$DebugPort,
    [ValidateRange(1,2147483647)][int]$WebviewProcess,
    [long]$ExpectedWindow,
    [long]$ExpectedStartTicks,
    [ValidateRange(1,300)][int]$TimeoutSeconds = 40
)

$ErrorActionPreference = 'Stop'
$timer = [Diagnostics.Stopwatch]::StartNew()
$stage = 'setup'
$ids = 'none'

function Stop-DialogTest([string]$Reason) {
    [Console]::Error.WriteLine("native-dialog $Action failed at $stage ($Reason), control IDs $ids")
    exit 1
}

function Get-TestFolder([string]$Path) {
    if ($Path -notmatch '^[a-zA-Z]:[\\/]' -or $Path.Substring(2).Contains(':')) {
        Stop-DialogTest 'absolute local folder required'
    }
    $dir = [IO.DirectoryInfo]::new($Path)
    if (!$dir.Exists -or !$dir.Parent) { Stop-DialogTest 'missing folder or drive root' }
    for ($item = $dir; $null -ne $item; $item = $item.Parent) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { Stop-DialogTest 'reparse point' }
    }
    return $dir.FullName.TrimEnd('\')
}

function Get-ExerciseProfile {
    $local = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    $profile = Join-Path $local ('com.visualstorystudio.desktop.development\writer-v1\exercises\' + $Exercise.ToString('D'))
    $bindings = Get-TestFolder (Join-Path $profile 'bindings')
    $webview = Get-TestFolder (Join-Path $profile 'webview')
    if ([IO.Directory]::GetFileSystemEntries($bindings).Count -ne 0) {
        Stop-DialogTest 'exercise bindings are not empty'
    }
    return $webview
}

function Get-WebviewProof([string]$Root, [string]$NativeWebview) {
    if ($WebviewProcess) {
        $webPid = $WebviewProcess
    } else {
        $listener = @(Get-NetTCPConnection -LocalAddress '127.0.0.1' -LocalPort $DebugPort -State Listen)
        if ($listener.Count -ne 1 -or $listener[0].OwningProcess -le 0) {
            Stop-DialogTest 'expected unique loopback listener'
        }
        $webPid = $listener[0].OwningProcess
    }
    $web = Get-CimInstance -ClassName Win32_Process -Filter "ProcessId=$webPid"
    if (!$web -or $web.Name -ne 'msedgewebview2.exe' -or
        $web.CommandLine -notmatch '(?:^|\s)"?--webview-exe-name=vss-desktop-dev\.exe"?(?:\s|$)') {
        Stop-DialogTest 'loopback listener is not the embedded WebView2 browser'
    }
    if ($WebviewProcess -and $web.CommandLine -match '(?:^|\s)"?--remote-debugging-(?:port|pipe)(?:=|\s|$)') {
        Stop-DialogTest 'the controller exercise must not expose a debugger'
    }
    $pattern = '(?:^|\s)(?:"--user-data-dir=([^"]+)"|--user-data-dir="([^"]+)"|--user-data-dir=([^\s"]+))(?=\s|$)'
    $dir = [regex]::Match($web.CommandLine, $pattern, [Text.RegularExpressions.RegexOptions]::IgnoreCase)
    if (!$dir.Success) { Stop-DialogTest 'missing WebView2 user-data directory' }
    $path = [VssDialog]::LongPath((Get-TestFolder (($dir.Groups[1..3] | Where-Object Success | Select-Object -First 1).Value)))
    $source = $null
    foreach ($known in @(
        @{ Path = (Join-Path $Root 'isolated-webview'); Kind = 'test-root' },
        @{ Path = $NativeWebview; Kind = 'exercise-profile' }
    )) {
        if (![IO.Directory]::Exists($known.Path)) { continue }
        $prefix = [VssDialog]::LongPath($known.Path)
        if ([string]::Equals($path, $prefix, [StringComparison]::OrdinalIgnoreCase) -or
            $path.StartsWith("$prefix\", [StringComparison]::OrdinalIgnoreCase)) {
            $source = $known.Kind
            break
        }
    }
    if ($WebviewProcess -and $source -ne 'exercise-profile') { Stop-DialogTest 'controller must use its isolated exercise profile' }
    if (!$source) { Stop-DialogTest 'WebView2 user data are outside exercise directories' }
    return ("WEBVIEW {0} {1} {2}" -f $webPid, $DebugPort, $source)
}

try {
    $expectedClose = $PSBoundParameters.ContainsKey('ExpectedWindow') -or $PSBoundParameters.ContainsKey('ExpectedStartTicks')
    if (($expectedClose -and ($Action -ne 'close' -or $ExpectedWindow -le 0 -or $ExpectedStartTicks -le 0)) -or
        (($DebugPort -or $WebviewProcess) -and $Action -ne 'identify') -or ($DebugPort -and $WebviewProcess)) {
        Stop-DialogTest 'unexpected native identity arguments'
    }
    if (($Action -eq 'manuscript') -ne $PSBoundParameters.ContainsKey('ManuscriptName')) {
        Stop-DialogTest 'unexpected manuscript argument'
    }
    if ($Action -eq 'manuscript') {
        # Accept only named synthetic files in this particular exercise. No
        # path or wildcards are supplied to this mode, even by the test driver.
        $stage = 'synthetic manuscript validation'
        if ($Folder -or $AwaitInput -or $Title -cne '选择 TXT 或 Markdown 稿件' -or
            $ManuscriptName -cnotin @('初稿.txt','雪夜.TXT','春分.markdown','截断.txt',
                '控制字符.md','超限.txt','错误格式.csv','退潮之前.md')) {
            Stop-DialogTest 'unknown manuscript fixture'
        }
        $root = Get-TestFolder $env:VSS_NATIVE_TEST_ROOT
        if ([IO.Path]::GetFileName($root) -ne ('vss-writing-' + $Exercise.ToString('D'))) {
            Stop-DialogTest 'exercise folder mismatch'
        }
        $dir = Get-TestFolder (Join-Path $root '合成稿件')
        $file = Get-Item -LiteralPath (Join-Path $dir $ManuscriptName) -Force
        if ($file -isnot [IO.FileInfo] -or $file.LinkType -or $file.Name -cne $ManuscriptName -or
            $file.Attributes -band ([IO.FileAttributes]::ReparsePoint -bor [IO.FileAttributes]::Offline -bor [IO.FileAttributes]::Device)) {
            Stop-DialogTest 'invalid manuscript fixture'
        }
        $Folder = $file.FullName
    } elseif ($Action -eq 'folder') {
        $stage = 'synthetic folder validation'
        $root = Get-TestFolder $env:VSS_NATIVE_TEST_ROOT
        $Folder = Get-TestFolder $Folder
        if (!$Folder.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase) -and
            ![string]::Equals($Folder, $root, [StringComparison]::OrdinalIgnoreCase)) {
            Stop-DialogTest 'outside test root'
        }
    } elseif ($Folder) {
        Stop-DialogTest 'unexpected folder'
    }
    $stage = 'process validation'
    $app = Get-Process -Id $AppPid
    if ($app.ProcessName -ne 'vss-desktop-dev') { Stop-DialogTest 'unexpected executable' }
    $target = Get-CimInstance -ClassName Win32_Process -Filter "ProcessId=$AppPid"
    if (!$target -or $target.CommandLine -notmatch ('(?:^|\s)"?--exercise=' + $Exercise.ToString('D') + '"?(?:\s|$)')) {
        Stop-DialogTest 'not the isolated exercise process'
    }
    if ($Action -in 'identify','manuscript' -or $expectedClose) {
        $root = Get-TestFolder $env:VSS_NATIVE_TEST_ROOT
        if ([IO.Path]::GetFileName($root) -ne ('vss-writing-' + $Exercise.ToString('D')) -or
            $app.Path -ne $env:VSS_TEST_EXE -or $target.ExecutablePath -ne $app.Path -or
            $target.ParentProcessId -ne [int]$env:VSS_TEST_PARENT) {
            Stop-DialogTest 'executable, exercise folder or parent mismatch'
        }
    }
    $stage = 'Win32 setup'
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class VssDialog {
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern uint GetLongPathName(string path, StringBuilder output, uint size);
    delegate bool Visit(IntPtr h, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint tid, Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint command);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode)]
    static extern IntPtr SetText(IntPtr h, uint msg, IntPtr w, string value, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode)]
    static extern IntPtr ReadText(IntPtr h, uint msg, IntPtr w, StringBuilder value, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int count);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);

    public static bool Owned(IntPtr h, uint pid) {
        uint actual;
        return h != IntPtr.Zero && GetWindowThreadProcessId(h, out actual) != 0 && actual == pid;
    }
    public static bool Close(IntPtr h, uint pid) {
        return Owned(h, pid) && PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero); // WM_CLOSE
    }
    public static string LongPath(string path) {
        var output = new StringBuilder(32768);
        var length = GetLongPathName(path, output, (uint)output.Capacity);
        if (length == 0 || length >= output.Capacity) throw new InvalidOperationException();
        return output.ToString().TrimEnd('\\');
    }
    public static bool MainTitle(IntPtr window, uint pid, string title) {
        if (!Owned(window, pid) || GetWindow(window, 4) != IntPtr.Zero) return false;
        var text = new StringBuilder(512);
        GetWindowText(window, text, text.Capacity);
        return text.ToString() == title;
    }
    public static IntPtr MainFromThread(uint tid, uint pid, string title) {
        var result = IntPtr.Zero;
        EnumThreadWindows(tid, delegate(IntPtr window, IntPtr ignored) {
            if (!MainTitle(window, pid, title)) return true;
            result = window;
            return false;
        }, IntPtr.Zero);
        return result;
    }
    // Some Windows hosts expose all three standard controls as UIA Panes,
    // without Value or Invoke patterns. Only accept the direct shell controls.
    static IntPtr Control(IntPtr dialog, uint pid, int id, string name) {
        var h = GetDlgItem(dialog, id);
        var klass = new StringBuilder(64);
        if (!Owned(h, pid) || !IsWindowVisible(h) || !IsWindowEnabled(h)) return IntPtr.Zero;
        GetClassName(h, klass, klass.Capacity);
        return klass.ToString() == name ? h : IntPtr.Zero;
    }
    public static bool Direct(IntPtr dialog, uint pid, string path) {
        if (!Owned(dialog, pid)) return false;
        bool cancel = String.IsNullOrEmpty(path);
        var button = Control(dialog, pid, cancel ? 2 : 1, "Button");
        if (button == IntPtr.Zero) return false;
        if (!cancel) {
            var edit = Control(dialog, pid, 1152, "Edit");
            if (edit == IntPtr.Zero) return false;
            IntPtr result;
            var readback = new StringBuilder(path.Length + 2);
            if (SetText(edit, 12, IntPtr.Zero, path, 2, 4000, out result) == IntPtr.Zero ||
                result == IntPtr.Zero || ReadText(edit, 13, (IntPtr)readback.Capacity, readback, 2, 4000, out result) == IntPtr.Zero ||
                readback.ToString() != path) throw new InvalidOperationException();
        }
        if (!Owned(dialog, pid) || !Owned(button, pid) ||
            !PostMessage(button, 0x00F5, IntPtr.Zero, IntPtr.Zero)) throw new InvalidOperationException();
        return true;
    }
    public static IntPtr Find(uint tid, uint pid, IntPtr owner, string title) {
        IntPtr result = IntPtr.Zero;
        EnumThreadWindows(tid, delegate(IntPtr h, IntPtr ignored) {
            if (!Owned(h, pid) || !IsWindowVisible(h) || GetWindow(h, 4) != owner) return true; // GW_OWNER
            var buf = new StringBuilder(512);
            GetClassName(h, buf, buf.Capacity);
            if (buf.ToString() != "#32770") return true;
            GetWindowText(h, buf, buf.Capacity);
            if (buf.ToString() != title) return true;
            result = h;
            return false;
        }, IntPtr.Zero);
        return result;
    }
}
'@
    $stage = 'main window'
    $webviewSmoke = $DebugPort -or $WebviewProcess -or $expectedClose
    $mainTitle = 'Visual Story Studio · 写作工作台'
    do {
        $app.Refresh()
        if ($app.HasExited) { Stop-DialogTest 'process exited' }
        $main = $app.MainWindowHandle
        if ($webviewSmoke) {
            if ([VssDialog]::MainTitle($main, $AppPid, $mainTitle)) { break }
            $main = [IntPtr]::Zero
            foreach ($thread in $app.Threads) {
                $main = [VssDialog]::MainFromThread($thread.Id, $AppPid, $mainTitle)
                if ($main -ne [IntPtr]::Zero) { break }
            }
        }
        if ([VssDialog]::Owned($main, $AppPid)) { break }
        Start-Sleep -Milliseconds 100
    } while ($timer.Elapsed.TotalSeconds -lt $TimeoutSeconds)
    if (![VssDialog]::Owned($main, $AppPid)) { Stop-DialogTest 'timeout' }

    if ($Action -eq 'identify') {
        if ($app.HasExited) { Stop-DialogTest 'unexpected exit' }
        if ($DebugPort -or $WebviewProcess) {
            $stage = 'isolated WebView2'
            $profile = Get-ExerciseProfile
            Write-Output (Get-WebviewProof $root $profile)
        }
        Write-Output ("FIXTURE {0} {1} {2} {3}" -f $AppPid, $main.ToInt64(), [VssDialog]::GetDpiForWindow($main), $app.StartTime.ToUniversalTime().Ticks)
        exit 0
    }
    if ($Action -eq 'close') {
        $stage = 'WM_CLOSE'
        if ($expectedClose) {
            if ($main.ToInt64() -ne $ExpectedWindow -or $app.StartTime.ToUniversalTime().Ticks -ne $ExpectedStartTicks) {
                Stop-DialogTest 'window or process start identity changed'
            }
            Get-ExerciseProfile | Out-Null
        }
        if ($AwaitInput) {
            [Console]::Out.WriteLine('ARMED')
            [Console]::Out.Flush()
            if ([Console]::ReadLine() -ne 'close') { Stop-DialogTest 'no close signal' }
            if ($app.HasExited) { Stop-DialogTest 'process already exited' }
        }
        if (![VssDialog]::Close($main, $AppPid)) { Stop-DialogTest 'message rejected' }
        Write-Output 'native-dialog WM_CLOSE posted'
        exit 0 # The caller checks the editor save handshake and process exit.
    }

    $stage = 'owned folder dialog'
    if ([string]::IsNullOrWhiteSpace($Title)) { Stop-DialogTest 'exact title required' }
    Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
    $dialog = [IntPtr]::Zero
    do {
        $app.Refresh()
        if ($app.HasExited) { Stop-DialogTest 'process exited' }
        foreach ($thread in $app.Threads) {
            $dialog = [VssDialog]::Find($thread.Id, $AppPid, $main, $Title)
            if ($dialog -ne [IntPtr]::Zero) { break }
        }
        if ($dialog -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 100
    } while ($timer.Elapsed.TotalSeconds -lt $TimeoutSeconds)
    if ($dialog -eq [IntPtr]::Zero) { Stop-DialogTest 'timeout' }

    $stage = 'dialog controls'
    $window = [Windows.Automation.AutomationElement]::FromHandle($dialog)
    $type = [Windows.Automation.AutomationElement]::ControlTypeProperty
    $edit = [Windows.Automation.PropertyCondition]::new($type, [Windows.Automation.ControlType]::Edit)
    $button = [Windows.Automation.PropertyCondition]::new($type, [Windows.Automation.ControlType]::Button)
    $filter = [Windows.Automation.OrCondition]::new($edit, $button)
    $targetId = if ($Action -eq 'cancel') { '2' } else { '1' }
    $direct = $false
    do {
        if ([VssDialog]::Direct($dialog, $AppPid, $Folder)) {
            $direct = $true
            break
        }
        $controls = $window.FindAll([Windows.Automation.TreeScope]::Descendants, $filter)
        $fields = @()
        $buttons = @()
        $found = foreach ($control in $controls) {
            $info = $control.Current
            $id = $info.AutomationId
            $kind = $info.ControlType.ProgrammaticName.Split('.')[-1]
            if ($id -match '^\d{1,10}$') { "$kind=$id" }
            if (!$info.IsEnabled -or $info.IsOffscreen) { continue }
            if ($kind -eq 'Button' -and $id -eq $targetId) { $buttons += $control }
            if ($kind -eq 'Edit' -and $id -in '1152','1001','1148','FileNameControlHost') { $fields += $control }
        }
        $ids = ($found | Sort-Object -Unique) -join ','
        if ($buttons.Count -eq 1 -and ($Action -eq 'cancel' -or $fields.Count -eq 1)) { break }
        if ($timer.Elapsed.TotalSeconds -ge $TimeoutSeconds) { Stop-DialogTest 'missing or ambiguous' }
        Start-Sleep -Milliseconds 150
    } while ($true)

    if (!$direct -and $Action -in 'folder','manuscript') {
        $stage = 'path input'
        $value = $fields[0].GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        $value.SetValue($Folder)
        if ($value.Current.Value -cne $Folder) { Stop-DialogTest 'readback mismatch' }
    }
    $stage = 'dialog button'
    if (!$direct) {
        if (![VssDialog]::Owned($dialog, $AppPid)) { Stop-DialogTest 'window lost' }
        $buttons[0].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
    while ([VssDialog]::Owned($dialog, $AppPid)) {
        if ($timer.Elapsed.TotalSeconds -ge $TimeoutSeconds) { Stop-DialogTest 'still open' }
        Start-Sleep -Milliseconds 100
    }
    if ($app.HasExited) { Stop-DialogTest 'process exited' }
    Write-Output "native-dialog $Action dismissed"
} catch {
    # Do not print paths, window names, UI text or exception messages.
    Stop-DialogTest $_.Exception.GetType().Name
}
