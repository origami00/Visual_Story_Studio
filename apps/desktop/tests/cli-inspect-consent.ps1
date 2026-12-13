# Windows desktop exercise only. Operates an identified child CLI process.
param(
    [Parameter(Mandatory)][int]$AppPid,
    [Parameter(Mandatory)][int]$ParentPid,
    [Parameter(Mandatory)][guid]$Exercise,
    [Parameter(Mandatory)][guid]$ProjectId,
    [Parameter(Mandatory)][guid]$WorkId,
    [guid]$NodeId = [guid]::Empty,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][ValidateSet('approve','cancel')][string]$Choice
)
$ErrorActionPreference = 'Stop'
$proc = Get-CimInstance Win32_Process -Filter "ProcessId=$AppPid"
$exerciseArg = [regex]::Escape('--exercise=' + $Exercise.ToString('D'))
if (!$proc -or $proc.ParentProcessId -ne $ParentPid -or $proc.ExecutablePath -ne $Exe -or
    [IO.Path]::GetFileName($Exe) -ne 'vss-desktop-dev.exe' -or
    $proc.CommandLine -notmatch ('\s--cli\s+"?' + $exerciseArg + '"?\s*$')) {
    throw 'Not the exact synthetic CLI process.'
}
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class VssCliConsent {
    delegate bool Visit(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder text, int count);
    [DllImport("user32.dll", EntryPoint="SendMessageTimeoutW", CharSet=CharSet.Unicode)]
    static extern IntPtr Read(IntPtr h, uint msg, IntPtr w, StringBuilder text, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);

    static bool Owned(IntPtr h, uint pid) {
        uint actual;
        return h != IntPtr.Zero && GetWindowThreadProcessId(h, out actual) != 0 && actual == pid;
    }
    static bool ClassIs(IntPtr h, string expected) {
        var actual = new StringBuilder(64);
        GetClassName(h, actual, actual.Capacity);
        return actual.ToString() == expected;
    }
    public static long Choose(uint pid, int id, string title, string project, string work, string node) {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr h, IntPtr none) {
            if (!Owned(h,pid) || !IsWindowVisible(h) || !ClassIs(h,"#32770")) return true;
            var name = new StringBuilder(128);
            GetWindowText(h,name,name.Capacity);
            if (name.ToString() != title) return true;
            var expected = false;
            EnumChildWindows(h, delegate(IntPtr item, IntPtr data) {
                if (!Owned(item,pid) || !ClassIs(item,"Static")) return true;
                var content = new StringBuilder(4096);
                IntPtr result;
                if (Read(item,13,(IntPtr)content.Capacity,content,2,1000,out result) == IntPtr.Zero) return true;
                var text = content.ToString();
                expected = text.Contains(project) && text.Contains(work) && (node.Length == 0 || text.Contains(node));
                return !expected;
            },IntPtr.Zero);
            if (!expected) return true;
            var button = GetDlgItem(h,id);
            if (Owned(button,pid) && IsWindowEnabled(button) && IsWindowVisible(button) &&
                ClassIs(button,"Button") && PostMessage(button,0x00F5,IntPtr.Zero,IntPtr.Zero)) {
                found = h;
                return false;
            }
            return true;
        },IntPtr.Zero);
        return found.ToInt64();
    }
}
'@
# Construct the Unicode title without assuming a PowerShell file-codepage.
$title = 'vss ' + (-join (0x5F00,0x53D1,0x7248,0x20,0xB7,0x20,0x7EC8,0x7AEF,0x4E1A,0x52A1,0x8BF7,0x6C42 |
    ForEach-Object {[char]$_}))
$target = if ($NodeId -eq [guid]::Empty) { '' } else { $NodeId.ToString('D') }
$button = if ($Choice -eq 'approve') { 1 } else { 2 }
for ($i = 0; $i -lt 250; $i++) {
    $window = [VssCliConsent]::Choose($AppPid, $button, $title, $ProjectId.ToString('D'), $WorkId.ToString('D'), $target)
    if ($window -gt 0) {
        [Console]::WriteLine("CONSENT $AppPid $window $Choice")
        exit 0
    }
    if (!(Get-Process -Id $AppPid -ErrorAction SilentlyContinue)) { throw 'CLI exited before showing the exact consent dialog.' }
    Start-Sleep -Milliseconds 100
}
throw 'The exact isolated CLI consent dialog did not appear.'
