$ErrorActionPreference = "Stop"
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath

Write-Host "=== Visual Story Studio Foundation validation ==="

$required = @(
  "AGENTS.md",
  "docs/development/FOUNDATION_REPOSITORY_AUDIT.md",
  "docs/development/WEBCODING_FOUNDATION_BASELINE.md",
  "docs/development/AGENT_ROSTER.md",
  "docs/development/FOUNDATION_TASK_BOARD.md",
  "docs/development/MODEL_VALIDATION_MATRIX.md",
  "docs/development/WINDOWS_ENVIRONMENT_AUDIT.md",
  "docs/development/GIT_WORKFLOW.md"
)

$missing = @($required | Where-Object { -not (Test-Path -LiteralPath (Join-Path $repoRoot $_)) })
if ($missing.Count -gt 0) {
  throw ("Missing required Foundation files: " + ($missing -join ", "))
}
Write-Host "[PASS] Required Foundation files: $($required.Count)"

$roster = Get-Content -LiteralPath (Join-Path $repoRoot "docs/development/AGENT_ROSTER.md") -Raw
$ids = [regex]::Matches($roster, '(?m)^\|\s*([A-I][0-9]{2})\s*\|') |
  ForEach-Object { $_.Groups[1].Value } |
  Sort-Object -Unique

if ($ids.Count -ne 30) {
  throw "Expected 30 unique registered agent IDs, found $($ids.Count)."
}
if ($roster -notmatch '(?m)^\|\s*A01\s*\|' -or $roster -notmatch '(?m)^\|\s*I03\s*\|') {
  throw "Roster boundary IDs A01 or I03 are missing."
}
Write-Host "[PASS] Agent roster: $($ids.Count) unique roles"

$baseline = Get-Content -LiteralPath (Join-Path $repoRoot "docs/development/WEBCODING_FOUNDATION_BASELINE.md") -Raw

if ($baseline -notmatch '(?i)Windows') {
  throw "Windows-native target policy is missing from the baseline."
}

# Accept the policy's meaning in either Chinese or English. Do not require
# the literal English heading 'No Docker'.
$dockerPolicyPattern = '(?is)(禁止|不采用|不使用|不得).{0,120}(Docker|容器)|(Docker|Docker Compose|容器).{0,160}(禁止|不采用|不使用|不得|不作为.{0,30}前置条件)'
if ($baseline -notmatch $dockerPolicyPattern) {
  throw "No-Docker policy is missing or cannot be recognized in the baseline."
}
Write-Host "[PASS] Windows-native and no-Docker policies"

Write-Host "Foundation validation passed: required files, 30 unique roles, Windows-native target, and no-Docker policy."
