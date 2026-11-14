$ErrorActionPreference = "Stop"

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

$missing = @($required | Where-Object { -not (Test-Path $_) })
if ($missing.Count -gt 0) {
  Write-Error ("Missing required Foundation files: " + ($missing -join ", "))
}

$roster = Get-Content "docs/development/AGENT_ROSTER.md" -Raw
$ids = [regex]::Matches($roster, '(?m)^\|\s*([A-I][0-9]{2})\s*\|') |
  ForEach-Object { $_.Groups[1].Value } |
  Sort-Object -Unique

if ($ids.Count -ne 30) {
  Write-Error "Expected 30 unique registered agent IDs, found $($ids.Count)."
}

if ($roster -notmatch 'A01' -or $roster -notmatch 'I03') {
  Write-Error "Roster boundary IDs are missing."
}

$baseline = Get-Content "docs/development/WEBCODING_FOUNDATION_BASELINE.md" -Raw
if ($baseline -notmatch 'No Docker' -or $baseline -notmatch 'Windows') {
  Write-Error "No-Docker / Windows-native policy missing from baseline."
}

Write-Host "Foundation validation passed: required files, 30 unique roles, and no-Docker Windows baseline."
