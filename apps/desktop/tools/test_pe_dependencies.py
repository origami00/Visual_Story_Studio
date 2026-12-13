"""Exercise bounded PE import parsing and offline dependency resolution."""

import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

from pe_dependencies import Image, PackageError, audit

OPTIONAL = 0x98
SECTIONS = OPTIONAL + 0xF0
REGULAR_DIR = OPTIONAL + 112 + 8
DELAY_DIR = OPTIONAL + 112 + 13 * 8
REGULAR_TABLE = 0x240
DELAY_TABLE = 0x2C0
NAME_START = 0x400
TOOL = Path(__file__).with_name("pe_dependencies.py")


def pe(regular=(), delay=(), *, dll=False, subsystem=2, machine=0x8664):
    """Create only the PE headers and import bytes needed for static fixtures."""
    data = bytearray(0xA00)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 0x3C, 0x80)
    data[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<HHIIIHH", data, 0x84, machine, 1, 0, 0, 0, 0xF0, 0x22 | (0x2000 if dll else 0))
    struct.pack_into("<H", data, OPTIONAL, 0x20B)
    struct.pack_into("<I", data, OPTIONAL + 16, 0x1010)
    struct.pack_into("<II", data, OPTIONAL + 56, 0x2000, 0x200)
    struct.pack_into("<H", data, OPTIONAL + 68, subsystem)
    struct.pack_into("<I", data, OPTIONAL + 108, 16)
    data[SECTIONS:SECTIONS + 8] = b".rdata\0\0"
    struct.pack_into("<IIII", data, SECTIONS + 8, 0x800, 0x1000, 0x800, 0x200)

    def rva(offset):
        return 0x1000 + offset - 0x200

    cursor = NAME_START
    for names, header, table, stride in ((regular, REGULAR_DIR, REGULAR_TABLE, 20),
                                         (delay, DELAY_DIR, DELAY_TABLE, 32)):
        if names:
            struct.pack_into("<II", data, header, rva(table), stride * (len(names) + 1))
        for index, name in enumerate(names):
            raw = name if isinstance(name, bytes) else name.encode("ascii") + b"\0"
            descriptor = ((1, rva(cursor), 0x1610, 0x1620, 0x1630, 0, 0, 0)
                          if stride == 32 else (0x1630, 0, 0, rva(cursor), 0x1620))
            struct.pack_into("<" + "I" * len(descriptor), data, table + stride * index, *descriptor)
            data[cursor:cursor + len(raw)] = raw
            cursor += len(raw)
    return data


class ImageTests(unittest.TestCase):
    def test_canonicalizes_dll_names_and_keeps_import_kinds(self):
        image = Image(pe(["Kernel32.DLL", "MY.dll", "kernel32.dll"], ["USER32.DLL", "My.DLL"]), "gui-exe")
        self.assertEqual(image.dependencies(1), ["kernel32.dll", "my.dll"])
        self.assertEqual(image.dependencies(13, delay=True), ["my.dll", "user32.dll"])
        self.assertEqual(image.subsystem, "gui")
        self.assertEqual(Image(pe(dll=True, subsystem=3), "dll").subsystem, "console")

    def test_rejects_wrong_machine_image_kind_and_subsystem(self):
        cases = [
            (pe(machine=0x14C), "gui-exe", "AMD64"),
            (pe(machine=0xAA64), "gui-exe", "AMD64"),
            (pe(dll=True), "gui-exe", "kind"),
            (pe(), "dll", "kind"),
            (pe(subsystem=3), "gui-exe", "Windows GUI"),
        ]
        for data, kind, problem in cases:
            with self.subTest(kind=kind, problem=problem), self.assertRaisesRegex(PackageError, problem):
                Image(data, kind)

    def test_rejects_truncated_or_overlapping_sections(self):
        image = pe(["kernel32.dll"])
        with self.assertRaisesRegex(PackageError, "file section"):
            Image(image[:0x900], "gui-exe")
        struct.pack_into("<H", image, 0x86, 2)
        struct.pack_into("<IIII", image, SECTIONS + 40 + 8, 0x40, 0x1100, 0, 0)
        with self.assertRaisesRegex(PackageError, "Overlapping"):
            Image(image, "gui-exe")
        image = pe()
        struct.pack_into("<I", image, OPTIONAL + 108, 17)
        with self.assertRaisesRegex(PackageError, "data directories"):
            Image(image, "gui-exe")

    def test_rejects_missing_terminators_and_unbacked_import_rvas(self):
        image = pe(["kernel32.dll"])
        struct.pack_into("<I", image, REGULAR_DIR + 4, 20)
        with self.assertRaisesRegex(PackageError, "null descriptor"):
            Image(image, "gui-exe").dependencies(1)
        image = pe(["kernel32.dll"])
        struct.pack_into("<I", image, REGULAR_TABLE + 12, 0x1900)
        struct.pack_into("<I", image, SECTIONS + 8, 0xA00)
        with self.assertRaisesRegex(PackageError, "file-backed"):
            Image(image, "gui-exe").dependencies(1)
        image = pe(["kernel32.dll"])
        struct.pack_into("<I", image, REGULAR_TABLE + 16, 0)
        with self.assertRaisesRegex(PackageError, "file-backed"):
            Image(image, "gui-exe").dependencies(1)

    def test_rejects_legacy_delay_attributes_and_incomplete_directory(self):
        image = pe(delay=["ole32.dll"])
        struct.pack_into("<I", image, DELAY_TABLE, 0)
        with self.assertRaisesRegex(PackageError, "must use RVA"):
            Image(image, "gui-exe").dependencies(13, delay=True)
        for value in [(0, 64), (0x10C0, 1)]:
            image = pe()
            struct.pack_into("<II", image, DELAY_DIR, *value)
            with self.subTest(value=value), self.assertRaisesRegex(PackageError, "directory range"):
                Image(image, "gui-exe").dependencies(13, delay=True)

    def test_rejects_non_basename_device_or_unterminated_dll_names(self):
        for raw in ["..\\foreign.dll", "sub/path.dll", "alt:target.dll", "CON.dll", "com1.x.dll",
                    "unresolved.exe", b"bad\xff.dll\0", b"x" * 129 + b".dll"]:
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                Image(pe([raw]), "gui-exe").dependencies(1)


class DirectoryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.program = self.root / "candidate.exe"
        self.extensions = self.root / "extensions"
        self.extensions.mkdir()

    def test_resolves_and_hashes_recursive_dlls_with_cycles_and_explicit_windows_dlls(self):
        self.program.write_bytes(pe(["LoAdEr.dll", "Kernel32.dll"], ["plugin.dll"]))
        loader = self.root / "Loader.DLL"
        loader.write_bytes(pe(["kernel32.dll"], ["plugin.dll"], dll=True, subsystem=3))
        plugin = self.extensions / "PLUGIN.DLL"
        plugin.write_bytes(pe(["loader.dll"], dll=True))
        loader_digest = hashlib.sha256(loader.read_bytes()).hexdigest()
        report = audit(self.program, dependency_dirs=[self.extensions, self.root],
                       windows_dlls=["KERNEL32.dll"], dll_digests=[("loader.dll", loader_digest)])
        self.assertTrue(report["allImportsAccountedFor"])
        entries = {entry["name"]: entry for entry in report["dependencies"]}
        self.assertEqual(entries["kernel32.dll"]["status"], "declared-windows")
        self.assertEqual(entries["loader.dll"]["image"]["sha256"], loader_digest)
        self.assertEqual(entries["loader.dll"]["directoryIndex"], 0)
        self.assertEqual(entries["plugin.dll"]["directoryIndex"], 1)
        self.assertEqual(entries["plugin.dll"]["requestedBy"], [
            {"name": "Loader.DLL", "mode": "delay"}, {"name": "candidate.exe", "mode": "delay"},
        ])
        self.assertEqual(entries["loader.dll"]["requestedBy"], [
            {"name": "PLUGIN.DLL", "mode": "regular"}, {"name": "candidate.exe", "mode": "regular"},
        ])
        with self.assertRaisesRegex(PackageError, "Dependency SHA-256"):
            audit(self.program, dependency_dirs=[self.extensions], dll_digests=[("loader.dll", "0" * 64)])
        with self.assertRaisesRegex(PackageError, "root PE SHA-256"):
            audit(self.program, expected_sha256="0" * 64)
        with self.assertRaisesRegex(PackageError, "No imported local DLL"):
            audit(self.program, windows_dlls=["kernel32.dll"], dll_digests=[("kernel32.dll", "0" * 64)])

    def test_reports_missing_delay_import_and_fails_unless_in_inventory_mode(self):
        self.program.write_bytes(pe(["kernel32.dll"], ["plugin.dll"]))
        args = [sys.executable, "-B", str(TOOL), str(self.program), "--windows-dll", "kernel32.dll"]
        incomplete = subprocess.run(args, text=True, capture_output=True, check=False)
        self.assertEqual(incomplete.returncode, 2)
        self.assertFalse(json.loads(incomplete.stdout)["allImportsAccountedFor"])
        inventory = subprocess.run([*args, "--inventory"], text=True, capture_output=True, check=True)
        self.assertEqual(json.loads(inventory.stdout), json.loads(incomplete.stdout))
        (self.root / "plugin.dll").write_bytes(pe(dll=True))
        complete = subprocess.run(args, text=True, capture_output=True, check=True)
        self.assertTrue(json.loads(complete.stdout)["allImportsAccountedFor"])

    def test_rejects_ambiguous_files_and_windows_declarations(self):
        self.program.write_bytes(pe(["plugin.dll"]))
        (self.root / "Plugin.DLL").write_bytes(pe(dll=True))
        (self.extensions / "plugin.dll").write_bytes(pe(dll=True))
        with self.assertRaisesRegex(PackageError, "Ambiguous dependency"):
            audit(self.program, dependency_dirs=[self.extensions])
        with self.assertRaisesRegex(PackageError, "Both a local and a Windows"):
            audit(self.program, windows_dlls=["plugin.dll"])

    def test_rejects_wrong_architecture_and_nonregular_dependencies(self):
        self.program.write_bytes(pe(["plugin.dll"]))
        dependency = self.root / "plugin.dll"
        dependency.mkdir()
        with self.assertRaisesRegex(PackageError, "regular"):
            audit(self.program)
        dependency.rmdir()
        dependency.write_bytes(pe(dll=True, machine=0x14C))
        with self.assertRaisesRegex(PackageError, "AMD64"):
            audit(self.program)
        dependency.write_bytes(pe())
        with self.assertRaisesRegex(PackageError, "kind"):
            audit(self.program)

    def test_rejects_linked_dll_or_linked_dependency_directory(self):
        self.program.write_bytes(pe(["plugin.dll"]))
        target = self.extensions / "actual.dll"
        target.write_bytes(pe(dll=True))
        link = self.root / "plugin.dll"
        try:
            link.symlink_to(target)
        except (OSError, NotImplementedError):
            self.skipTest("Creating Windows symlinks requires an enabled test privilege.")
        with self.assertRaisesRegex(PackageError, "non-reparse PE"):
            audit(self.program)
        link.unlink()
        linked_dir = self.root / "linked"
        linked_dir.symlink_to(self.extensions, target_is_directory=True)
        with self.assertRaisesRegex(PackageError, "non-reparse directories"):
            audit(self.program, dependency_dirs=[linked_dir])

    def test_can_inspect_an_independent_root_dll_and_a_self_import(self):
        dll = self.root / "loader.dll"
        dll.write_bytes(pe(["LOADER.DLL"], dll=True))
        report = audit(dll, kind="dll")
        self.assertTrue(report["allImportsAccountedFor"])
        self.assertEqual(report["dependencies"][0]["status"], "root")

    def test_cli_rejects_malformed_input_even_in_inventory_mode(self):
        self.program.write_bytes(pe(["../outside.dll"]))
        result = subprocess.run([sys.executable, "-B", os.fspath(TOOL), os.fspath(self.program), "--inventory"],
                                text=True, capture_output=True, check=False)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Invalid DLL basename", result.stderr)
        self.assertFalse(result.stdout)


if __name__ == "__main__":
    unittest.main()
