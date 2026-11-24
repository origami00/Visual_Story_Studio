[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Plan,
    [Parameter(Mandatory)][string]$OutputDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$pins = Get-Content -Raw -LiteralPath $Plan | ConvertFrom-Json
if ($pins.schema_version -ne 1 -or $pins.repository -cne $env:GITHUB_REPOSITORY -or
    $pins.repository -cnotmatch '\A[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\z' -or -not $env:VSS_UPGRADE_DOWNLOAD_TOKEN) {
    throw 'The upgrade pins do not match the authorized GitHub repository.'
}
$api = "https://api.github.com/repos/$($pins.repository)"
$headers = @{
    Authorization = "Bearer $env:VSS_UPGRADE_DOWNLOAD_TOKEN"
    Accept = 'application/vnd.github+json'
    'X-GitHub-Api-Version' = '2022-11-28'
}
$binaryHeaders = $headers.Clone()
$binaryHeaders.Accept = 'application/octet-stream'

function Assert-Sha256([string]$Path, [string]$Expected) {
    $hash = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($hash -cne $Expected) { throw "Unexpected SHA-256 for $(Split-Path -Leaf $Path)." }
}

function Confirm-PackagePin($Pin) {
    if ($Pin.runtime_commit -cnotmatch '\A[0-9a-f]{40}\z' -or $Pin.sha256 -cnotmatch '\A[0-9a-f]{64}\z') {
        throw 'An upgrade package lacks a valid source SHA or SHA-256.'
    }
    $short = $Pin.runtime_commit.Substring(0, 8)
    if ($Pin.file -cne "VSS-Dashboard-Staging-$short-Setup.exe" -or
        $Pin.version -cnotmatch ('\A\d+\.\d+\.\d+-staging\+' + $short + '\z')) {
        throw 'The setup filename and version must match the pinned Staging runtime.'
    }
    return $short
}

if (-not [IO.Path]::IsPathFullyQualified($OutputDirectory)) { throw 'Use a new absolute runner path.' }
$output = [IO.Path]::GetFullPath($OutputDirectory)
$archive = "$output.zip"
if ((Test-Path -LiteralPath $output) -or (Test-Path -LiteralPath $archive)) { throw 'Use a fresh upgrade input directory.' }

$candidate = $pins.candidate
$short = Confirm-PackagePin $candidate
if ($candidate.archive_sha256 -cnotmatch '\A[0-9a-f]{64}\z' -or
    $candidate.packager_commit -cnotmatch '\A[0-9a-f]{40}\z' -or $candidate.artifact_id -le 0 -or $candidate.run_id -le 0) {
    throw 'The candidate needs exact Artifact, archive and packager pins.'
}
$run = Invoke-RestMethod "$api/actions/runs/$($candidate.run_id)" -Headers $headers -TimeoutSec 30
if ($run.name -cne 'Dashboard Staging Package Windows' -or $run.repository.full_name -cne $pins.repository -or
    $run.head_sha -cne $candidate.packager_commit -or $run.status -cne 'completed' -or $run.conclusion -cne 'success') {
    throw 'The candidate must come from the exact successful private Staging packaging run.'
}
$artifact = Invoke-RestMethod "$api/actions/artifacts/$($candidate.artifact_id)" -Headers $headers -TimeoutSec 30
if ($artifact.expired -or $artifact.workflow_run.id -ne $candidate.run_id -or
    $artifact.name -cne "dashboard-staging-$short-$($candidate.run_id)" -or
    $artifact.digest -cne "sha256:$($candidate.archive_sha256)") {
    throw 'The candidate artifact is expired or differs from the upgrade pins.'
}
Invoke-WebRequest "$api/actions/artifacts/$($artifact.id)/zip" -Headers $headers -TimeoutSec 60 -OutFile $archive
Assert-Sha256 $archive $candidate.archive_sha256
$expected = @($candidate.file, 'staging-package.json', 'staging-install-smoke.json')
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try {
    $entries = @($zip.Entries | ForEach-Object FullName)
    if ($entries.Count -ne $expected.Count -or @(Compare-Object $entries $expected -CaseSensitive).Count) {
        throw 'The candidate archive must contain exactly the setup, manifest and installation evidence.'
    }
} finally { $zip.Dispose() }

Expand-Archive -LiteralPath $archive -DestinationPath $output
$setup = Join-Path $output $candidate.file
Assert-Sha256 $setup $candidate.sha256
$manifest = Get-Content -Raw -LiteralPath (Join-Path $output 'staging-package.json') | ConvertFrom-Json
$smoke = Get-Content -Raw -LiteralPath (Join-Path $output 'staging-install-smoke.json') | ConvertFrom-Json
if ($manifest.schema_version -ne 1 -or $manifest.environment -cne 'staging' -or $manifest.payload.Count -ne 7 -or
    $manifest.runtime_commit -cne $candidate.runtime_commit -or $manifest.packager_commit -cne $candidate.packager_commit -or
    $manifest.version -cne $candidate.version -or $manifest.installer.file -cne $candidate.file -or
    $manifest.installer.sha256 -cne $candidate.sha256 -or $manifest.installer.length -ne (Get-Item -LiteralPath $setup).Length -or
    -not $smoke.standard_user -or $smoke.runtime_commit -cne $candidate.runtime_commit -or
    $smoke.packager_commit -cne $candidate.packager_commit -or $smoke.installer_sha256 -cne $candidate.sha256) {
    throw 'Candidate manifest and standard-user evidence do not bind the downloaded package.'
}

if ($pins.baselines.Count -lt 1 -or $pins.baselines.Count -gt 4) { throw 'Configure between one and four released upgrade baselines.' }
$seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
[void]$seen.Add($candidate.file)
foreach ($baseline in $pins.baselines) {
    $short = Confirm-PackagePin $baseline
    if ($baseline.tag -cne "dashboard-staging-$short" -or $baseline.asset_id -le 0 -or -not $seen.Add($baseline.file)) {
        throw 'Expected a distinct published Staging baseline and asset pin.'
    }
    $tag = Invoke-RestMethod "$api/git/ref/tags/$($baseline.tag)" -Headers $headers -TimeoutSec 30
    $release = Invoke-RestMethod "$api/releases/tags/$($baseline.tag)" -Headers $headers -TimeoutSec 30
    if ($tag.object.type -cne 'commit' -or $tag.object.sha -cne $baseline.runtime_commit -or
        $release.draft -or $release.tag_name -cne $baseline.tag) {
        throw 'A published baseline tag differs from its pinned runtime.'
    }
    $asset = @($release.assets | Where-Object { $_.id -eq $baseline.asset_id -and $_.name -ceq $baseline.file })
    if ($asset.Count -ne 1 -or $asset[0].digest -cne "sha256:$($baseline.sha256)") {
        throw 'The published installer metadata differs from its pinned SHA-256.'
    }
    $path = Join-Path $output $baseline.file
    Invoke-WebRequest "$api/releases/assets/$($asset[0].id)" -Headers $binaryHeaders -TimeoutSec 60 -OutFile $path
    Assert-Sha256 $path $baseline.sha256
    Write-Host "Verified published Staging baseline $($baseline.runtime_commit)."
}

$pins | Select-Object schema_version,candidate,baselines | ConvertTo-Json -Depth 6 |
    Set-Content -LiteralPath (Join-Path $output 'upgrade-inputs.json') -Encoding utf8NoBOM
Write-Host "Verified target Staging runtime $($candidate.runtime_commit)."
