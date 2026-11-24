[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$RuntimeRoot,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z')][string]$RuntimeCommit,
    [Parameter(Mandatory)][ValidatePattern('\A[0-9a-f]{40}\z')][string]$PackagerCommit,
    [Parameter(Mandatory)][string]$MakeNsisPath,
    [Parameter(Mandatory)][string]$OutputDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Assert-Checkout([string]$Root, [string]$Expected) {
    $head = git -C $Root rev-parse --verify HEAD
    if ($LASTEXITCODE -ne 0 -or $head -cne $Expected) {
        throw "Expected checkout $Expected."
    }
    git -C $Root diff --quiet HEAD --
    if ($LASTEXITCODE -ne 0) {
        throw "Tracked files differ from checkout $Expected."
    }
}

$runtime = (Resolve-Path -LiteralPath $RuntimeRoot).ProviderPath
$packager = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).ProviderPath
Assert-Checkout $runtime $RuntimeCommit
Assert-Checkout $packager $PackagerCommit

$compiler = (Resolve-Path -LiteralPath $MakeNsisPath).ProviderPath
$nsisVersion = & $compiler /VERSION
if ($LASTEXITCODE -ne 0 -or $nsisVersion -cne 'v3.13') {
    throw 'The approved Staging packaging compiler is MakeNSIS v3.13.'
}

$cargoManifest = Join-Path $runtime 'dashboard/service/Cargo.toml'
$metadata = cargo +1.100.0 metadata --offline --locked --no-deps --format-version 1 --manifest-path $cargoManifest
if ($LASTEXITCODE -ne 0) {
    throw 'Could not read the approved Dashboard package version.'
}
$packages = @((($metadata -join [Environment]::NewLine) | ConvertFrom-Json).packages |
    Where-Object name -ceq 'vss-dashboard-service')
if ($packages.Count -ne 1 -or $packages[0].version -cnotmatch '\A\d{1,5}\.\d{1,5}\.\d{1,5}\z') {
    throw 'Expected one vss-dashboard-service version with three numeric components.'
}
$version = $packages[0].version
if (@($version.Split('.') | Where-Object { [int]$_ -gt 65535 }).Count) {
    throw 'A Dashboard version component cannot be represented in installer metadata.'
}
$short = $RuntimeCommit.Substring(0, 8)
$displayVersion = "$version-staging+$short"
$installerName = "VSS-Dashboard-Staging-$short-Setup.exe"

if (-not [IO.Path]::IsPathFullyQualified($OutputDirectory)) {
    throw 'Use an absolute path for the new output directory.'
}
$output = [IO.Path]::GetFullPath($OutputDirectory)
$parent = (Resolve-Path -LiteralPath (Split-Path -Parent $output)).ProviderPath
if (Test-Path -LiteralPath $output) {
    throw 'Choose a new output directory to preserve existing Staging artifacts.'
}
$work = Join-Path $parent ('vss-staging-inputs-' + [guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $work)
try {
    $payload = Join-Path $work 'payload'
    [void](New-Item -ItemType Directory -Path $payload)
    $runtimeFiles = @(
        'scripts/dashboard/start-dashboard.ps1',
        'dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe',
        'dashboard/web/dist/index.html',
        'dashboard/web/dist/assets/app.js',
        'dashboard/web/dist/assets/app.css'
    )
    foreach ($relative in $runtimeFiles) {
        $file = Get-Item -LiteralPath (Join-Path $runtime $relative)
        if ($file.PSIsContainer -or $file.Length -le 0 -or
            ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Expected a nonempty build file at $relative."
        }
        $directory = $file.Directory
        while ($directory -and $directory.FullName -ine $runtime) {
            if ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw "Build paths cannot contain a reparse point: $relative."
            }
            $directory = $directory.Parent
        }
        if (-not $directory -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Build file is outside the ordinary runtime checkout: $relative."
        }
        $destination = Join-Path $payload $relative
        [void](New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force)
        Copy-Item -LiteralPath $file.FullName -Destination $destination
    }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Start-Staging.cmd') -Destination $payload
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Dashboard-Staging.nsi') -Destination $work
    @(
        'Visual Story Studio Dashboard Staging',
        "Version $displayVersion",
        "Runtime source $RuntimeCommit",
        'Windows x64. Starting the dashboard requires PowerShell 7.',
        'Reinstalling in the same directory retains the existing Start Menu shortcut.',
        'Staging data is kept under the current user''s LocalAppData.'
    ) | Set-Content -LiteralPath (Join-Path $payload 'README.txt') -Encoding utf8NoBOM

    $entries = foreach ($relative in ($runtimeFiles + @('Start-Staging.cmd', 'README.txt'))) {
        $file = Get-Item -LiteralPath (Join-Path $payload $relative)
        [ordered]@{
            path = $relative
            length = $file.Length
            sha256 = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        }
    }

    Push-Location -LiteralPath $work
    try {
        & $compiler /V2 "/DVSS_INSTALLER=$installerName" "/DVSS_NUMERIC_VERSION=$version.0" "/DVSS_DISPLAY_VERSION=$displayVersion" Dashboard-Staging.nsi
        if ($LASTEXITCODE -ne 0) {
            throw 'MakeNSIS did not build the Staging setup.'
        }
    } finally {
        Pop-Location
    }
    $setup = Get-Item -LiteralPath (Join-Path $work $installerName)
    if ($setup.PSIsContainer -or $setup.Length -le 0) {
        throw 'The Staging setup is missing.'
    }
    $manifest = [ordered]@{
        schema_version = 1
        environment = 'staging'
        architecture = 'x86_64-pc-windows-msvc'
        version = $displayVersion
        runtime_commit = $RuntimeCommit
        packager_commit = $PackagerCommit
        nsis_version = $nsisVersion
        installer = [ordered]@{
            file = $installerName
            length = $setup.Length
            sha256 = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        }
        payload = @($entries)
    }
    [void](New-Item -ItemType Directory -Path $output)
    Copy-Item -LiteralPath $setup.FullName -Destination $output
    $manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $output 'staging-package.json') -Encoding utf8NoBOM
    Write-Output "Built $installerName for runtime $RuntimeCommit."
} finally {
    $resolvedWork = (Resolve-Path -LiteralPath $work).ProviderPath
    $workItem = Get-Item -LiteralPath $resolvedWork
    if ($resolvedWork -ine $work -or (Split-Path -Parent $resolvedWork) -ine $parent -or
        $workItem.Name -cnotmatch '\Avss-staging-inputs-[0-9a-f]{32}\z' -or
        ($workItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Temporary packaging directory no longer matches its creation scope.'
    }
    Remove-Item -LiteralPath $resolvedWork -Recurse -Force
}
