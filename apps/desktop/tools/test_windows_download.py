"""In-memory programs are PE format fixtures and are never executed."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from portable_pe import PackageError
from test_gnu_stamp import GNU, stamped
from test_pe_dependencies import pe
from test_windows_portable import archive_for, COMMIT, executable, ROWS
import windows_download as download


class DownloadTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.archive = self.root / "candidate.zip"
        self.proof = self.root / "proof.json"
        self.probe = {"commit": COMMIT, "archiveSha256": archive_for(self.archive),
                      "exeSha256": download.digest(executable()), "schema": len(ROWS),
                      "nativeClose": True, "projectCenter": True, "cli": True,
                      "webview": {"height": 600, "width": 800, "scale": 1},
                      "transport": "webview2-controller", "debugPort": 0, "exitCode": 0,
                      "ipc": {"listProjects": 0, "registeredProjects": 0, "invalidRegistrations": 0}}

    def test_candidate_needs_matching_bytes_and_native_workflow_result(self):
        def check(**overrides):
            self.proof.write_text(json.dumps(self.probe | overrides), encoding="utf-8")
            return download.checked_msvc(self.archive, self.proof, COMMIT, "0.1.0", ROWS)

        self.assertEqual(check(), executable())
        for key, different in (("commit", "1" * 40), ("archiveSha256", "0" * 64),
                               ("exeSha256", "a" * 64), ("cli", False), ("schema", 8),
                               ("webview", {}), ("nativeClose", False), ("projectCenter", False),
                               ("transport", "other"), ("debugPort", 4000), ("exitCode", 1), ("ipc", {})):
            with self.subTest(key=key), self.assertRaises(PackageError):
                check(**{key: different})
        self.archive.write_bytes(self.archive.read_bytes() + b"changed")
        with self.assertRaises(PackageError):
            check()

    def test_gnu_has_its_own_source_and_lineage(self):
        program = self.root / "app.exe"
        raw = stamped(9002, GNU + b"\0\0")
        program.write_bytes(raw)
        self.assertEqual(download.checked_gnu(program, COMMIT, "0.1.0", ROWS), raw)
        with self.assertRaises(PackageError):
            download.checked_gnu(program, "c" * 40, "0.1.0", ROWS)
        program.write_bytes(executable())
        with self.assertRaises(PackageError):
            download.checked_gnu(program, COMMIT, "0.1.0", ROWS)

    def test_only_system_imports_or_the_pinned_loader(self):
        kernel = "kernel32.dll"
        self.assertEqual(download.audit_program(pe([kernel]), None), [kernel])
        self.assertEqual(download.audit_program(pe([kernel, "ComBase.DLL"]), None), ["combase.dll", kernel])
        self.assertEqual(download.audit_program(pe([kernel, "CldApi.dll"]), None), ["cldapi.dll", kernel])
        with self.assertRaises(PackageError):
            download.audit_program(pe([kernel, "combase-extra.dll"]), None)
        loader = pe(["user32.dll"], dll=True)
        program = pe([kernel, download.LOADER])
        with self.assertRaises(PackageError):
            download.audit_program(program, None)
        with self.assertRaises(PackageError):
            download.audit_program(program, loader)
        with patch.object(download, "LOADER_HASH", download.digest(loader)):
            self.assertEqual(download.audit_program(program, loader), [kernel, "user32.dll"])
        for name in ("unexpected.dll", "libgcc_s_seh-1.dll", "vcruntime140.dll", "cldapi-local.dll"):
            with self.subTest(name=name), self.assertRaises(PackageError):
                download.audit_program(pe([kernel], [name]), None)

    def test_development_extracts_separately_and_names_its_source(self):
        files = {download.PROGRAM: b"unchanged", "README.txt": download.readme("0.1.0", COMMIT),
                 "LICENSE.txt": b"license", "ThirdPartyNotices.txt": b"notices"}
        path = self.root / "trial.zip"
        download.publish_archive(path, files, 1704067200, COMMIT)
        folder = f"{download.PRODUCT} Development {COMMIT[:10]}/"
        with ZipFile(path) as archive:
            self.assertEqual(archive.namelist(), [folder + key for key in files])
            instructions = archive.read(folder + "README.txt").decode("utf-8-sig")
            self.assertIn(COMMIT, instructions)
            self.assertIn("开发试用版", instructions)
            self.assertEqual(archive.read(folder + download.PROGRAM), b"unchanged")
        with self.assertRaises(PackageError):
            download.publish_archive(self.root / "bad.zip", files, 1704067200, "../" + COMMIT)
        with self.assertRaises(PackageError):
            download.publish_archive(self.root / "extra.zip", files | {"CldApi.dll": b"bad"}, 1704067200, COMMIT)

    def test_single_level_extraction_and_no_overwrite(self):
        files = {download.PROGRAM: b"sample", "README.txt": download.readme("0.1.0"),
                 "LICENSE.txt": b"license", "ThirdPartyNotices.txt": b"notices"}
        self.assertIn(download.PROGRAM, files["README.txt"].decode("utf-8-sig"))
        for n, contents in enumerate((files, files | {download.LOADER: b"loader"})):
            path = self.root / f"test-{n}.zip"
            stamp = 1704067200
            digest = download.publish_archive(path, contents, stamp)
            with ZipFile(path) as archive:
                self.assertIsNone(archive.testzip())
                self.assertEqual(archive.namelist(), [download.PRODUCT + "/" + name for name in contents])
                self.assertEqual(archive.read(download.PRODUCT + "/" + download.PROGRAM), b"sample")
            with self.assertRaises(PackageError):
                download.publish_archive(path, contents | {download.PROGRAM: b"changed"}, stamp)
            self.assertEqual(digest, download.digest(path.read_bytes()))
            self.assertEqual(digest, download.publish_archive(self.root / f"copy-{n}.zip", contents, stamp))
        with self.assertRaises(PackageError):
            download.publish_archive(self.root / "bad.zip", files | {"../outside": b"bad"}, stamp)


if __name__ == "__main__":
    unittest.main()
