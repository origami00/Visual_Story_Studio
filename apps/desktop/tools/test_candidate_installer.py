"""Exercise the installer contract with generated PE archives and SQLite fixtures."""

import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from unittest import TestCase, main

from candidate_exercise import portable
from candidate_installer import (
    RECEIPT, SETUP, TEMPLATE, create_protected_fixture, exercise_program, fixture_snapshot,
    installer_plan, retire_program, setup_identity, verify_installer,
)
from test_windows_portable import ROWS, archive_for, executable


class InstallerFixtureTests(TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.old = self.root / "old.zip"
        self.new = self.root / "new.zip"
        self.old_sha = archive_for(self.old, commit="a" * 40)
        self.new_sha = archive_for(self.new, commit="b" * 40)
        self.old_plan = installer_plan(self.old, self.old_sha, "a" * 40)
        self.new_plan = installer_plan(self.new, self.new_sha, "b" * 40)

    def setup_fixture(self):
        directory = self.root / "installer"
        directory.mkdir()
        data = executable()
        identity = setup_identity(data)
        portable.write_bytes(directory / SETUP, data)
        portable.write_bytes(directory / RECEIPT, portable.json_bytes({
            **self.new_plan, "compilerExeSha256": "b" * 64, "installer": identity,
        }))
        return directory, data, identity["sha256"]

    def test_plan_binds_archive_and_uses_a_program_only_setup_recipe(self):
        self.assertNotEqual(self.old_plan["fixtureId"], self.new_plan["fixtureId"])
        self.assertEqual(self.new_plan["candidate"]["archiveSha256"], self.new_sha)
        self.assertEqual(self.new_plan["appId"], portable.APP_ID)
        self.assertEqual(self.new_plan["applicationId"], portable.APPLICATION_ID)
        self.assertEqual(self.new_plan["scope"], "synthetic-program-only")
        recipe = TEMPLATE.read_bytes()
        self.assertEqual(self.new_plan["recipeSha256"], portable.full_hash(recipe))
        for prohibited in (b"WriteReg", b"Delete", b"RMDir", b"Exec", b"Launch", b"CreateShortCut"):
            self.assertFalse(any(line.lstrip().startswith(prohibited) for line in recipe.splitlines()))
        for namespace in (b"ProgramFiles", b"APPDATA"):
            self.assertNotIn(namespace, recipe)
        for guard in (b"RequestExecutionLevel user", b"SetOverwrite off", b".vss-ready", b"StrCpy $INSTDIR"):
            self.assertIn(guard, recipe)
        with self.assertRaises(portable.PackageError):
            installer_plan(self.new, self.old_sha, "b" * 40)

    def test_verify_rejects_wrapper_digest_archive_mismatch_and_extra_file(self):
        directory, data, digest = self.setup_fixture()
        self.assertEqual(data, verify_installer(directory, digest, self.new_plan))
        with self.assertRaisesRegex(portable.PackageError, "separately recorded digest"):
            verify_installer(directory, "0" * 64, self.new_plan)
        with self.assertRaisesRegex(portable.PackageError, "Development source, lineage or payload"):
            verify_installer(directory, digest, self.old_plan)
        portable.write_bytes(directory / "unexpected.txt", b"fixture")
        with self.assertRaisesRegex(portable.PackageError, "only the installer"):
            verify_installer(directory, digest, self.new_plan)
        with self.assertRaisesRegex(portable.PackageError, "complete PE header"):
            setup_identity(b"MZ" + bytes(128))

    def test_cli_plan_is_portable_and_linux_builder_publishes_nothing(self):
        tool = Path(__file__).with_name("windows-candidate-verification.py")
        common = ["--candidate-zip", str(self.new), "--candidate-sha256", self.new_sha,
                  "--candidate-commit", "b" * 40]
        planned = subprocess.run([sys.executable, "-B", str(tool), "setup-plan", *common],
                                 check=True, capture_output=True)
        self.assertEqual(portable.strict_json(planned.stdout), self.new_plan)
        if os.name != "nt":
            output = self.root / "actual-installer"
            blocked = subprocess.run([
                sys.executable, "-B", str(tool), "setup-build", *common,
                "--makensis", str(self.root / "makensis.exe"),
                "--makensis-sha256", "b" * 64, "--installer-dir", str(output),
            ], capture_output=True, text=True)
            self.assertEqual(blocked.returncode, 1)
            self.assertIn("Windows x64 is required", blocked.stderr)
            self.assertFalse(output.exists())

    def test_install_upgrade_rollback_and_retirement_preserve_data_and_identity(self):
        protected = create_protected_fixture(self.root / "protected")
        initial = fixture_snapshot(protected)
        receipt = exercise_program(self.root, self.old, self.old_plan["candidate"],
                                   self.new, self.new_plan["candidate"], protected)
        self.assertEqual(receipt["rollback"], "same-lineage-restored")
        self.assertTrue(receipt["programPathRemoved"])
        self.assertEqual(fixture_snapshot(protected), initial)
        self.assertEqual(portable.current_release(self.root / "retired")["active"], self.old_sha)

    def test_later_lineage_installs_but_refuses_program_rollback(self):
        self.new.unlink()
        rows = ROWS + [[5, "d09_assets", "4" * 64]]
        later = archive_for(self.new, rows=rows, commit="b" * 40)
        later_plan = installer_plan(self.new, later, "b" * 40)
        protected = create_protected_fixture(self.root / "protected")
        receipt = exercise_program(self.root, self.old, self.old_plan["candidate"], self.new,
                                   later_plan["candidate"], protected)
        self.assertEqual(receipt["rollback"], "cross-lineage-refused")
        self.assertEqual(receipt["protectedBefore"], receipt["protectedAfter"])
        self.assertEqual(portable.current_release(self.root / "retired")["active"], later)

    def test_retirement_preserves_an_unexpected_file_and_active_program(self):
        program = self.root / "program"
        program.mkdir()
        portable.init(program)
        portable.stage(program, self.old, self.old_sha)
        portable.select_release(program, self.old_sha)
        portable.stage(program, self.new, self.new_sha)
        portable.select_release(program, self.new_sha)
        unexpected = program / "extraneous.txt"
        portable.write_bytes(unexpected, b"must be retained")
        with self.assertRaisesRegex(portable.PackageError, "Unexpected files"):
            retire_program(program, self.root / "retired", [self.old_sha, self.new_sha])
        self.assertEqual(unexpected.read_bytes(), b"must be retained")
        self.assertEqual(portable.current_release(program)["active"], self.new_sha)


if __name__ == "__main__":
    main()
