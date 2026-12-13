"""Public-helper privacy guards; native PowerShell tests require Windows."""
from pathlib import Path
import os
import re
import subprocess
import unittest

TOOLS = Path(__file__).resolve().parent
SCRIPTS = [TOOLS / "release-smoke.ps1", TOOLS / "release-smoke-0.1.0.ps1"]


class PublicHelperGuards(unittest.TestCase):
    def test_ascii_survives_windows_powershell_51_without_a_bom(self):
        for script in SCRIPTS:
            text = script.read_bytes().decode("ascii")
            self.assertTrue(text.startswith("#Requires -Version 5.1"))
            self.assertNotIn("\ufeff", text)

    def test_no_source_host_paths_links_or_external_toolchain(self):
        text = "\n".join(script.read_text(encoding="ascii") for script in SCRIPTS)
        for forbidden in [r"https?://", r"git@", r"/home/", r"/Users/", r"[A-Za-z]:[\\/]Users[\\/]",
                          r"Invoke-WebRequest", r"Invoke-RestMethod", r"Invoke-Expression", r"Start-BitsTransfer",
                          r"\b(?:node|npm|pnpm|cargo|rustup|git)(?:\.exe|\.cmd)?\s+(?:run|install|build|test|fetch|clone)"]:
            self.assertNotRegex(text, re.compile(forbidden, re.IGNORECASE))
        self.assertNotRegex(text, r"(?<![a-fA-F0-9])[a-fA-F0-9]{40}(?![a-fA-F0-9])")

    @unittest.skipUnless(os.name == "nt", "Windows PowerShell package checks not available on this host")
    def test_real_powershell_parser_and_synthetic_packages(self):
        subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-STA", "-File",
                        str(TOOLS / "test-release-smoke.ps1")], check=True, timeout=90)


if __name__ == "__main__":
    unittest.main()
