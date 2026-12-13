"""Synthetic PE and ZIP checks. No program is executed and no user data is read."""

from importlib.util import module_from_spec, spec_from_file_location
import io
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch
import warnings
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from portable_pe import PackageError, app_metadata

spec = spec_from_file_location("windows_portable", Path(__file__).with_name("windows-portable.py"))
portable = module_from_spec(spec)
spec.loader.exec_module(portable)

COMMIT = "e" * 40
ROWS = [
    [1, "p0_baseline", "0" * 64], [2, "d10_history", "1" * 64],
    [3, "command_receipts", "2" * 64], [4, "document_work_scope", "3" * 64],
]


def executable(commit=COMMIT, rows=ROWS, version=(0, 1, 0)):
    """Build only the bytes exercised by the read-only PE verifier."""
    image = bytearray(0xA00)
    image[:2] = b"MZ"
    struct.pack_into("<I", image, 0x3C, 0x80)
    image[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", image, 0x84, 0x8664, 1, 0, 0, 0, 0xF0, 0x22)
    optional = 0x98
    struct.pack_into("<H", image, optional, 0x20B)
    struct.pack_into("<H", image, optional + 68, 2)
    struct.pack_into("<I", image, optional + 108, 16)
    struct.pack_into("<II", image, optional + 128, 0x1000, 0x500)
    section = optional + 0xF0
    image[section:section + 8] = b".rsrc\0\0\0"
    struct.pack_into("<IIII", image, section + 8, 0x500, 0x1000, 0x600, 0x400)
    root = 0x400

    def directory(offset, entries):
        struct.pack_into("<HH", image, root + offset + 12, 0, len(entries))
        for i, (kind, child) in enumerate(entries):
            struct.pack_into("<II", image, root + offset + 16 + i * 8, kind, child)

    directory(0, [(10, 0x80000080), (16, 0x80000020)])
    directory(0x20, [(1, 0x80000040)])
    directory(0x40, [(1033, 0x60)])
    directory(0x80, [(9001, 0x800000A0)])
    directory(0xA0, [(1033, 0xC0)])
    major, minor, patch_version = version
    struct.pack_into("<II", image, root + 0x60, 0x1100, 92)
    pointer = root + 0x100
    struct.pack_into("<HHH", image, pointer, 92, 52, 0)
    key = "VS_VERSION_INFO\0".encode("utf-16-le")
    image[pointer + 6:pointer + 6 + len(key)] = key
    struct.pack_into("<6I", image, pointer + 40, 0xFEEF04BD, 0x10000, (major << 16) | minor,
                     patch_version << 16, (major << 16) | minor, patch_version << 16)
    stamp = f"VSS-PORTABLE-DEV:{commit}:{portable.full_hash(portable.json_bytes(rows))}\0".encode("ascii")
    struct.pack_into("<II", image, root + 0xC0, 0x1200, len(stamp))
    image[root + 0x200:root + 0x200 + len(stamp)] = stamp
    app_id = portable.APP_ID.encode("ascii")
    image[root + 0x380:root + 0x380 + len(app_id)] = app_id
    return bytes(image)


def archive_for(path, rows=ROWS, commit=COMMIT, version=(0, 1, 0), transform=None):
    exe = executable(commit=commit, rows=rows, version=version)
    manifest = portable.manifest_for(exe, ".".join(map(str, version)), commit, rows)
    payload = [(portable.EXE, exe), (portable.MANIFEST, portable.json_bytes(manifest)),
               (portable.INSTRUCTIONS, portable.PACKAGE_README)]
    if transform:
        payload = transform(payload)
    content = io.BytesIO()
    with ZipFile(content, "w", compression=ZIP_DEFLATED) as zipfile:
        for name, raw in payload:
            item = ZipInfo(name)
            item.create_system = 3
            item.external_attr = 0o100644 << 16
            with warnings.catch_warnings():
                warnings.simplefilter("ignore", UserWarning)
                zipfile.writestr(item, raw, compress_type=ZIP_DEFLATED)
    path.write_bytes(content.getvalue())
    return portable.full_hash(content.getvalue())


class WindowsPortableTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name)
        self.root = self.path / "portable"
        self.root.mkdir()
        portable.init(self.root)
        self.project = self.path / "synthetic-project"
        self.project.mkdir()
        self.marker = self.project / "data-fixture.txt"
        self.marker.write_text("original synthetic project contents\n", encoding="utf-8")

    def mounted(self, name, rows=ROWS, version=(0, 1, 0), commit=COMMIT):
        archive = self.path / (name + ".zip")
        digest = archive_for(archive, rows=rows, version=version, commit=commit)
        portable.stage(self.root, archive, digest)
        return digest

    def assert_project_untouched(self):
        self.assertEqual(self.marker.read_text(encoding="utf-8"), "original synthetic project contents\n")
        self.assertEqual([entry.name for entry in self.project.iterdir()], ["data-fixture.txt"])

    def test_resources_and_build_stamp(self):
        exe = executable()
        self.assertEqual(app_metadata(exe, portable.APP_ID)[0], "0.1.0")
        with self.assertRaisesRegex(PackageError, "source SHA"):
            portable.manifest_for(exe, "0.1.0", "f" * 40, ROWS)
        with self.assertRaisesRegex(PackageError, "versions disagree"):
            portable.manifest_for(exe, "0.1.1", COMMIT, ROWS)
        damaged = bytearray(exe)
        struct.pack_into("<H", damaged, 0x84, 0x14C)
        with self.assertRaisesRegex(PackageError, "x64"):
            app_metadata(bytes(damaged), portable.APP_ID)

    def test_pack_is_reproducible_and_never_replaces_an_existing_archive(self):
        exe = self.path / portable.EXE
        exe.write_bytes(executable())
        first, second = self.path / "first.zip", self.path / "second.zip"
        with patch.object(portable, "source_metadata", return_value=("0.1.0", ROWS)):
            report = portable.pack(exe, first, COMMIT)
            second_report = portable.pack(exe, second, COMMIT)
            self.assertEqual(first.read_bytes(), second.read_bytes())
            self.assertEqual(report, second_report)
            with self.assertRaises(FileExistsError):
                portable.pack(exe, first, COMMIT)
        verified, payload, _ = portable.verify_archive(first, report["archiveSha256"], COMMIT)
        self.assertEqual(verified, report)
        self.assertEqual(payload[portable.EXE], executable())

    def test_rejects_zip_traversal_duplicate_and_changed_executable(self):
        for index, transform in enumerate([
            lambda members: members + [("../another.exe", b"unexpected")],
            lambda members: members + [members[0]],
            lambda members: [(name, data + (b"!" if name == portable.EXE else b"")) for name, data in members],
        ]):
            archive = self.path / f"malformed-{index}.zip"
            digest = archive_for(archive, transform=transform)
            with self.assertRaises(PackageError):
                portable.stage(self.root, archive, digest)
        self.assertEqual(list((self.root / "releases").iterdir()), [])
        self.assertFalse((self.root / portable.POINTER).exists())
        self.assert_project_untouched()

    def test_stage_and_failed_activation_leave_the_previous_candidate_and_project(self):
        first = self.mounted("first")
        second = self.mounted("second", commit="f" * 40)
        old = portable.select_release(self.root, first)
        with patch.object(portable, "replace_pointer", side_effect=PermissionError("simulated locked pointer")):
            with self.assertRaises(PermissionError):
                portable.select_release(self.root, second)
        self.assertEqual(portable.current_release(self.root)["active"], first)
        self.assertEqual(Path(old["executable"]).read_bytes(), executable())
        self.assertEqual(portable.select_release(self.root, second)["previous"], first)
        self.assertEqual(portable.select_release(self.root, None, rollback=True)["active"], first)
        self.assert_project_untouched()

    def test_prevents_automatic_rollback_across_schema_changes(self):
        before = self.mounted("before")
        after = self.mounted("after", ROWS + [[5, "d09_assets", "4" * 64]])
        initial = portable.preflight(self.root, before)
        self.assertIsNone(initial["activeArchiveSha256"])
        self.assertFalse((self.root / portable.POINTER).exists())
        portable.select_release(self.root, before, expected_pointer=initial["expectedPointerSha256"])
        pointer_before = (self.root / portable.POINTER).read_bytes()
        planned = portable.preflight(self.root, after)
        self.assertEqual((planned["activeOpenVersion"], planned["candidateOpenVersion"]), (4, 5))
        self.assertEqual((planned["activeArchiveSha256"], planned["candidateArchiveSha256"]), (before, after))
        self.assertFalse(planned["retainsProgramRollback"])
        self.assertEqual((self.root / portable.POINTER).read_bytes(), pointer_before)
        with self.assertRaisesRegex(PackageError, "changed after preflight"):
            portable.select_release(self.root, after, expected_pointer=initial["expectedPointerSha256"])
        portable.select_release(self.root, after, expected_pointer=planned["expectedPointerSha256"])
        with self.assertRaisesRegex(PackageError, "identical project schema"):
            portable.select_release(self.root, None, rollback=True)
        with self.assertRaisesRegex(PackageError, "downgrade"):
            portable.select_release(self.root, before)
        with self.assertRaisesRegex(PackageError, "downgrade"):
            portable.preflight(self.root, before)
        self.assertEqual(portable.current_release(self.root)["active"], after)
        self.assert_project_untouched()

    def test_tampered_staged_copy_is_rejected_before_activation(self):
        before = self.mounted("before")
        after = self.mounted("after", commit="f" * 40)
        portable.select_release(self.root, before)
        planned = portable.preflight(self.root, after)
        self.assertTrue(planned["retainsProgramRollback"])
        staged = self.root / "releases" / after / portable.EXE
        staged.write_bytes(executable())
        with self.assertRaisesRegex(PackageError, "Staged file differs"):
            portable.select_release(self.root, after, expected_pointer=planned["expectedPointerSha256"])
        with self.assertRaisesRegex(PackageError, "Staged file differs"):
            portable.preflight(self.root, after)
        self.assertEqual(portable.current_release(self.root)["active"], before)
        self.assert_project_untouched()

    def test_rolls_back_a_damaged_program_using_its_verified_archive_lineage(self):
        before = self.mounted("before")
        after = self.mounted("after", commit="f" * 40)
        portable.select_release(self.root, before)
        selected = portable.select_release(self.root, after)
        Path(selected["executable"]).write_bytes(b"damaged program")
        with self.assertRaises(PackageError):
            portable.current_release(self.root)
        self.assertEqual(portable.select_release(self.root, None, rollback=True)["active"], before)
        self.assert_project_untouched()

    def test_cannot_initialize_over_existing_project_material(self):
        with self.assertRaisesRegex(PackageError, "empty directory"):
            portable.init(self.project)
        self.assert_project_untouched()


if __name__ == "__main__":
    unittest.main()
