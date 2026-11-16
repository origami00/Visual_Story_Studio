#Requires -Version 5.1
# Dot-source before native Rust commands. Changes only the current process PATH.
# Already-running parent applications cannot inherit a child's environment change.
$vssRustBin = Join-Path $env:USERPROFILE '.cargo\bin'
foreach ($vssToolName in @('rustup', 'rustc', 'cargo')) {
    if (-not (Test-Path -LiteralPath (Join-Path $vssRustBin ($vssToolName + '.exe')) -PathType Leaf)) {
        throw ('Rust installation is incomplete: missing ' + $vssToolName + '.exe in the user cargo directory.')
    }
}
$vssPathBefore = $env:Path
$vssOtherPaths = @($env:Path -split ';' | Where-Object { $_.TrimEnd('\') -ine $vssRustBin.TrimEnd('\') })
$env:Path = $vssRustBin + ';' + ($vssOtherPaths -join ';')
foreach ($vssToolName in @('rustup', 'rustc', 'cargo')) {
    $vssResolvedCommand = Get-Command $vssToolName -CommandType Application -ErrorAction Stop | Select-Object -First 1
    if ($vssResolvedCommand.Source -ine (Join-Path $vssRustBin ($vssToolName + '.exe'))) {
        $env:Path = $vssPathBefore
        throw ('Unexpected executable resolution for ' + $vssToolName)
    }
}
[pscustomobject]@{
    rust_commands_resolved = $true
    process_path_changed = ($vssPathBefore -cne $env:Path)
    persistent_path_changed = $false
    scope = 'current process and subsequently launched children'
}
