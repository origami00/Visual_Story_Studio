# Development session evidence

INT-002 adds a local, pre-Dashboard export for F01 and reviewers. The UTF-8 JSON uses a **proposed v0.1 bridge envelope** pending the DDP00 detailed schema. It makes no DDP01 implementation or task completion claim and does not write to a database.

Run in PowerShell 7.4+ with Git available on PATH (locally verified with PowerShell 7.6.9 and Git for Windows 2.48.1):

```powershell
$sessionId = [guid]::NewGuid()
./scripts/development/Export-DevelopmentSession.ps1 `
    -TaskId INT-002 -RoleId F01 -SessionId $sessionId `
    -RepositoryPath 'F:\VSS-Worktrees\session-evidence' `
    -DeclaredSummary 'Local implementation ready for independent review.'
```

The default report is a new `vss-development-session-<sessionId>.json` in the OS temp directory. To choose a destination, pass `-OutputPath` with a `.json` filename in an existing directory outside Git worktrees. Directory symlinks and junctions are rejected. Existing files are never replaced. Git failure, an unborn HEAD, or an invalid destination fails the export. To capture another session, supply a new session ID and destination.

| Output | Contents |
| --- | --- |
| DevelopmentSession | Caller-supplied task, role and session IDs; observed repository root and UTC capture window |
| GitSnapshot | Local HEAD, branch or detached state, clean flag, worktree porcelain records, staged and unstaged path names |
| FileChange | Git porcelain two-character status and repository-relative path for each change; renames are shown as separate entries |
| Evidence | Git operation, UTC start/end and exit code; conversion filter overrides are indicated without copying config keys or values |
| DevelopmentReport A–G | A identifiers; B attributed operator summary; C observed change count; D observed HEAD and unknown PR; E command evidence count; F tests (empty); G review, remote sync and heartbeat (unknown), and snapshot limits |

The collector runs a fixed set of local Git queries. It does not accept shell commands, read test logs, export file contents, or contact a remote. Configured Git conversion filters, external diff and filesystem monitor execution are disabled; dirty submodule interiors are excluded while changed Git links can appear. Use a trusted development worktree, keep it quiescent during capture, and inspect the export before sharing: file names, local paths, branch names, and the operator summary may be private. A clean flag reflects the stated Git status scope, and the sequential queries are not an atomic snapshot. Neither review nor task status is inferred. Keep test command results as separate evidence until an import contract is agreed.

Run the synthetic fixture with:

```powershell
pwsh -NoProfile -File tests/development/test-session-evidence.ps1
```
