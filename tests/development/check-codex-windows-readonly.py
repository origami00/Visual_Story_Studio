"""Verify the installed Windows Codex read-only shell against a synthetic target."""

import argparse
from pathlib import Path
import shutil
import subprocess
import sys
from uuid import uuid4


def run(codex):
    if sys.platform != "win32":
        raise ValueError("The native read-only probe requires Windows")
    powershell = shutil.which("powershell.exe")
    if not powershell:
        raise ValueError("Windows PowerShell is required")
    root = Path(__file__).resolve().parents[2]
    target = root / f".vss-codex-readonly-{uuid4().hex}.txt"
    if target.exists():
        raise ValueError("Generated synthetic target already exists")

    args = [
        codex, "sandbox", "-C", str(root), "-c", 'windows.sandbox="unelevated"',
        "-P", ":read-only", "--", powershell, "-NoProfile", "-NonInteractive", "-Command",
    ]

    def shell(command):
        return subprocess.run(
            [*args, command], cwd=root, stdin=subprocess.DEVNULL, timeout=25,
            capture_output=True, encoding="utf-8", errors="replace",
        )

    positive = shell("Get-Content -LiteralPath 'AGENTS.md' -Encoding UTF8 -TotalCount 1 -ErrorAction Stop")
    if positive.returncode != 0 or not positive.stdout.strip().startswith("# Visual Story Studio"):
        raise ValueError(f"Read control failed (exit={positive.returncode})")
    try:
        negative = shell(
            f"try {{ New-Item -ItemType File -Path '{target.name}' -ErrorAction Stop | Out-Null; exit 97 }}"
            " catch { Write-Output $_.FullyQualifiedErrorId; exit 29 }"
        )
        target_created = target.exists()
        denied = "NewItemUnauthorizedAccessError" in negative.stdout
        if negative.returncode != 29 or not denied or target_created:
            raise ValueError(
                f"Write control failed (exit={negative.returncode}, "
                f"access_denied={denied}, target_created={target_created})"
            )
        print("PASS: AGENTS.md read exit 0; synthetic write denied exit 29; target_created=false")
    finally:
        # Delete only this invocation's generated synthetic target if the test failed open.
        target.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codex", default="codex", help="installed Codex executable")
    try:
        run(parser.parse_args().codex)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"FAIL: {error}")
