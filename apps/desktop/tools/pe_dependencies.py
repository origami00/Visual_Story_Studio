#!/usr/bin/env python3
"""Inspect a Windows x64 PE and explicitly supplied DLLs without loading them."""

import argparse
from collections import deque
from dataclasses import dataclass
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import stat
import struct
import sys

from portable_pe import PackageError, require

MAX_IMAGE = 192 * 1024 * 1024
MAX_TOTAL_BYTES = 512 * 1024 * 1024
MAX_IMAGES = 512
MAX_DESCRIPTORS = 512
MAX_NAME = 128
AMD64 = 0x8664
EXECUTABLE = 0x0002
DLL = 0x2000
REPARSE_POINT = 0x400
DLL_NAME = re.compile(r"[a-z0-9][a-z0-9_.+-]*\.dll", re.IGNORECASE | re.ASCII)
DEVICE = re.compile(r"(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])", re.IGNORECASE | re.ASCII)


def module_name(name):
    require(len(name) <= MAX_NAME and DLL_NAME.fullmatch(name)
            and not DEVICE.fullmatch(name.split(".")[0]), "Invalid DLL basename.")
    return name.lower()


def digest_argument(value):
    require(re.fullmatch(r"[0-9a-f]{64}", value), "Expected a lowercase SHA-256.")
    return value


def dll_digest_argument(value):
    name, separator, digest = value.partition("=")
    require(separator, "Expected DLL=SHA256.")
    return module_name(name), digest_argument(digest)


@dataclass(frozen=True)
class Section:
    address: int
    end: int
    offset: int
    length: int


class Image:
    def __init__(self, data, kind):
        self.data = data
        require(data[:2] == b"MZ", "Missing DOS executable header.")
        pe, = self.unpack("<I", 0x3C)
        require(64 <= pe <= len(data) - 24 and data[pe:pe + 4] == b"PE\0\0",
                "Invalid PE signature.")
        machine, count, _, _, _, optional_length, flags = self.unpack("<HHIIIHH", pe + 4)
        require(machine == AMD64 and flags & EXECUTABLE and 1 <= count <= 96,
                "Expected an executable AMD64 PE image.")
        require(kind in ("gui-exe", "dll") and bool(flags & DLL) == (kind == "dll"),
                "PE executable/DLL kind differs from the requested kind.")
        optional = pe + 24
        optional_end = optional + optional_length
        magic, = self.unpack("<H", optional)
        require(magic == 0x20B and 112 <= optional_length and optional_end <= len(data),
                "Invalid PE32+ optional header.")
        subsystem, = self.unpack("<H", optional + 68)
        require(subsystem == 2 or (kind == "dll" and subsystem == 3),
                "Expected a Windows GUI executable or Windows DLL.")
        self.subsystem = "gui" if subsystem == 2 else "console"
        entry_rva, = self.unpack("<I", optional + 16)
        image_size, header_size = self.unpack("<II", optional + 56)
        directory_count, = self.unpack("<I", optional + 108)
        require(directory_count <= 16 and optional + 112 + directory_count * 8 <= optional_end,
                "PE data directories exceed the optional header.")
        self.directories = [self.unpack("<II", optional + 112 + index * 8)
                            for index in range(directory_count)]
        require(optional_end + 40 * count <= header_size <= len(data) and header_size <= image_size,
                "PE section table exceeds the headers.")
        self.sections = []
        for index in range(count):
            virtual_size, address, length, offset = self.unpack("<IIII", optional_end + index * 40 + 8)
            end = address + max(virtual_size, length)
            require(header_size <= address <= end <= image_size and address < end,
                    "Invalid PE virtual section bounds.")
            require(length == 0 or header_size <= offset <= len(data) - length,
                    "Invalid PE file section bounds.")
            self.sections.append(Section(address, end, offset, length))
        self.disjoint([(s.address, s.end) for s in self.sections])
        self.disjoint([(s.offset, s.offset + s.length) for s in self.sections if s.length])
        if kind == "gui-exe" or entry_rva:
            self.file_range(entry_rva, 1)

    def unpack(self, fmt, offset):
        require(0 <= offset <= len(self.data) - struct.calcsize(fmt), "Truncated PE metadata.")
        return struct.unpack_from(fmt, self.data, offset)

    @staticmethod
    def disjoint(ranges):
        ordered = sorted(ranges)
        require(all(left[1] <= right[0] for left, right in zip(ordered, ordered[1:])),
                "Overlapping PE section ranges.")

    def file_range(self, address, size):
        for section in self.sections:
            delta = address - section.address
            if 0 <= delta <= section.length - size:
                return section.offset + delta, section.offset + section.length
        raise PackageError("PE import data lies outside file-backed sections.")

    def virtual_address(self, address, size):
        require(any(section.address <= address <= section.end - size for section in self.sections),
                "PE import data lies outside virtual sections.")

    def name(self, address):
        start, section_end = self.file_range(address, 1)
        stop = self.data.find(b"\0", start, min(section_end, start + MAX_NAME + 1))
        require(stop > start, "Unterminated or empty PE DLL name.")
        return module_name(self.data[start:stop].decode("ascii"))

    def dependencies(self, index, delay=False):
        address, size = self.directories[index] if index < len(self.directories) else (0, 0)
        if (address, size) == (0, 0):
            return []
        record = "<8I" if delay else "<5I"
        stride = struct.calcsize(record)
        require(address > 0 and size >= stride, "Invalid PE import directory range.")
        start, _ = self.file_range(address, size)
        names = set()
        for entry in range(min(size // stride, MAX_DESCRIPTORS + 1)):
            fields = self.unpack(record, start + entry * stride)
            if not any(fields):
                return sorted(names)
            require(entry < MAX_DESCRIPTORS, "Too many PE import descriptors.")
            if delay:
                attributes, name_rva, module_handle, address_table, names_table, bound, unload, _ = fields
                require(attributes == 1 and module_handle and names_table,
                        "An x64 delay import must use RVA descriptors.")
                self.virtual_address(module_handle, 8)
                for table in (names_table, bound, unload):
                    if table:
                        self.file_range(table, 8)
            else:
                names_table, _, _, name_rva, address_table = fields
                if names_table:
                    self.file_range(names_table, 8)
            self.file_range(address_table, 8)
            names.add(self.name(name_rva))
        raise PackageError("PE import directory lacks a bounded null descriptor.")


def directory_path(path):
    path = Path(os.path.abspath(path))
    require(os.name != "nt" or not path.drive.startswith("\\"),
            "Use local dependency directories.")
    for part in [*reversed(path.parents), path]:
        info = part.lstat()
        require(stat.S_ISDIR(info.st_mode) and not getattr(info, "st_file_attributes", 0) & REPARSE_POINT,
                "Dependency directories must be regular non-reparse directories.")
    return path


def identity(info):
    return (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def regular_file(path):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and not getattr(info, "st_file_attributes", 0) & REPARSE_POINT,
            f"Expected a regular non-reparse PE file: {path.name}")
    return info


def read_pe(path, limit):
    directory_path(path.parent)
    before = regular_file(path)
    require(0 < before.st_size <= min(limit, MAX_IMAGE), f"PE exceeds the audit size limit: {path.name}")
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
    with os.fdopen(os.open(path, flags), "rb") as stream:
        require(identity(os.fstat(stream.fileno())) == identity(before), "PE file changed before reading.")
        data = stream.read(before.st_size + 1)
        require(identity(os.fstat(stream.fileno())) == identity(before), "PE file changed during reading.")
    require(len(data) == before.st_size and identity(regular_file(path)) == identity(before),
            "PE file changed during reading.")
    return data


def inspect_file(path, kind, limit):
    data = read_pe(path, limit)
    pe = Image(data, kind)
    return {
        "name": path.name, "kind": kind, "machine": "x86_64", "subsystem": pe.subsystem,
        "bytes": len(data), "sha256": sha256(data).hexdigest(),
        "imports": pe.dependencies(1), "delayImports": pe.dependencies(13, delay=True),
    }


def audit(path, kind="gui-exe", dependency_dirs=(), windows_dlls=(), expected_sha256=None, dll_digests=()):
    pinned = {}
    for name, digest in dll_digests:
        name = module_name(name)
        require(name not in pinned, f"Duplicate DLL SHA-256 declaration: {name}")
        pinned[name] = digest_argument(digest)
    path = Path(os.path.abspath(path))
    directories = list(dict.fromkeys(directory_path(folder) for folder in (path.parent, *dependency_dirs)))
    windows = {module_name(name) for name in windows_dlls}
    index = {}
    for position, folder in enumerate(directories):
        for file in folder.iterdir():
            if file.suffix.lower() == ".dll":
                index.setdefault(file.name.lower(), []).append((position, file))

    root = inspect_file(path, kind, MAX_TOTAL_BYTES)
    require(expected_sha256 is None or root["sha256"] == digest_argument(expected_sha256),
            "The root PE SHA-256 differs from the expected value.")
    accounted = {}
    uses = {}
    pending = deque([root])
    total = root["bytes"]
    if kind == "dll":
        root_name = module_name(path.name)
        require(index.get(root_name) == [(0, path)] and root_name not in windows,
                "Ambiguous local or Windows declaration for the root DLL.")
        accounted[root_name] = {"status": "root"}

    while pending:
        parent = pending.popleft()
        for field, mode in (("imports", "regular"), ("delayImports", "delay")):
            for name in parent[field]:
                uses.setdefault(name, set()).add((parent["name"], mode))
                if name in accounted:
                    continue
                require(len(accounted) < MAX_IMAGES, "Too many PE dependencies.")
                entries = index.get(name, ())
                require(len(entries) <= 1, f"Ambiguous dependency across supplied directories: {name}")
                if name in windows:
                    require(not entries, f"Both a local and a Windows declaration exist for: {name}")
                    accounted[name] = {"status": "declared-windows"}
                elif entries:
                    position, file = entries[0]
                    require(module_name(file.name) == name, "Dependency filename differs from the PE import.")
                    child = inspect_file(file, "dll", MAX_TOTAL_BYTES - total)
                    require(name not in pinned or child["sha256"] == pinned[name],
                            f"Dependency SHA-256 differs from the expected value: {name}")
                    total += child["bytes"]
                    pending.append(child)
                    accounted[name] = {"status": "verified-file", "directoryIndex": position, "image": child}
                else:
                    accounted[name] = {"status": "unresolved"}

    for name in pinned:
        require(accounted.get(name, {}).get("status") == "verified-file",
                f"No imported local DLL matches the SHA-256 declaration: {name}")
    return {
        "format": "vss.pe-dependencies.v1", "root": root,
        "allImportsAccountedFor": all(value["status"] != "unresolved" for value in accounted.values()),
        "dependencies": [
            {"name": name, **accounted[name],
             "requestedBy": [{"name": parent, "mode": mode} for parent, mode in sorted(uses[name])]}
            for name in sorted(uses)
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("--kind", choices=("gui-exe", "dll"), default="gui-exe")
    parser.add_argument("--dependency-dir", type=Path, action="append", default=[],
                        help="Add a DLL directory after the image's directory (directory index 0).")
    parser.add_argument("--windows-dll", action="append", default=[], metavar="NAME",
                        help="Declare a DLL expected from Windows instead of a supplied file.")
    parser.add_argument("--expected-sha256", type=digest_argument)
    parser.add_argument("--dll-sha256", type=dll_digest_argument, metavar="DLL=SHA256", action="append", default=[],
                        help="Check the independently recorded SHA-256 of an imported local DLL.")
    parser.add_argument("--inventory", action="store_true", help="Report unresolved imports without failing.")
    args = parser.parse_args()
    try:
        result = audit(args.image, args.kind, args.dependency_dir, args.windows_dll,
                       args.expected_sha256, args.dll_sha256)
    except (OSError, ValueError) as error:
        parser.exit(1, f"PE dependencies: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0 if result["allImportsAccountedFor"] or args.inventory else 2


if __name__ == "__main__":
    sys.exit(main())
