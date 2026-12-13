#!/usr/bin/env python3
"""Prepare, verify and stage unsigned Development-only Windows ZIP candidates."""

import argparse
from contextlib import contextmanager
from hashlib import sha256
from io import BytesIO
import json
import os
import platform
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from uuid import uuid4
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile, ZipInfo

from portable_pe import PackageError, app_metadata, require

APP_ID = "com.visualstorystudio.desktop.development"
APPLICATION_ID = "0x56535344"
FORMAT = "vss.desktop.development.portable"
TARGET = "x86_64-pc-windows-msvc"
EXE = "vss-desktop-dev.exe"
MANIFEST = "manifest.json"
INSTRUCTIONS = "README.txt"
MARKER = ".vss-dev-portable.json"
LOCK = ".operation.lock"
POINTER = "current.json"
MAX_EXE = 192 * 1024 * 1024
MAX_JSON = 128 * 1024
MAX_ARCHIVE = MAX_EXE + 1024 * 1024
MIN_SCHEMA = 4
ROOT = Path(__file__).resolve().parents[3]
PACKAGE_README = (
    "Visual Story Studio Development portable candidate\n"
    "Windows x64 with Microsoft Edge WebView2 Runtime is required.\n"
    "This archive contains application files. The app uses its own Development profile.\n"
    "Open legacy Development projects through the application's explicit backup and upgrade flow.\n"
    "Preserve the verified pre-migration backup, project package and local registration.\n"
    "Use the packaged manifest to verify versions and SHA-256 before copying program files.\n"
).encode("utf-8")


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode("utf-8")


def strict_json(raw):
    def unique(entries):
        obj = {}
        for name, value in entries:
            require(name not in obj, f"Duplicate JSON key: {name}")
            obj[name] = value
        return obj
    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique)


def full_hash(raw):
    return sha256(raw).hexdigest()


def is_hex(value, size=64):
    return isinstance(value, str) and re.fullmatch(f"[0-9a-f]{{{size}}}", value) is not None


def release_key(value):
    require(is_hex(value), "Use the SHA-256 release identifier.")
    return value


def require_regular(path):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400,
            f"Expected a regular non-reparse file: {path}")
    return info


def directory_path(path, allow_missing_last=False):
    absolute = Path(os.path.abspath(path))
    for part in [*absolute.parents][::-1] + [absolute]:
        if allow_missing_last and part == absolute and not part.exists() and not part.is_symlink():
            continue
        info = part.lstat()
        require(stat.S_ISDIR(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400,
                f"Expected a regular non-reparse directory: {part}")
    return absolute


def read_regular(path, maximum):
    path = Path(path)
    directory_path(path.parent)
    before = require_regular(path)
    require(0 < before.st_size <= maximum, f"Unexpected file size: {path.name}")
    with path.open("rb") as file:
        actual = os.fstat(file.fileno())
        require((actual.st_dev, actual.st_ino, actual.st_size) == (before.st_dev, before.st_ino, before.st_size),
                "Input file changed before reading.")
        raw = file.read(maximum + 1)
    after = require_regular(path)
    require(len(raw) == before.st_size and (after.st_dev, after.st_ino, after.st_mtime_ns)
            == (before.st_dev, before.st_ino, before.st_mtime_ns), "Input file changed during reading.")
    return raw


def version_tuple(value):
    require(isinstance(value, str) and re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", value),
            "Expected a three-part product version.")
    result = tuple(int(field) for field in value.split("."))
    require(max(result) < 65536, "Product version exceeds the Windows resource range.")
    return result


def validate_lineage(rows):
    require(isinstance(rows, list) and MIN_SCHEMA <= len(rows) <= 10000, "Invalid migration lineage.")
    names = set()
    for index, row in enumerate(rows, 1):
        require(isinstance(row, list) and len(row) == 3 and type(row[0]) is int and row[0] == index
                and isinstance(row[1], str) and re.fullmatch(r"[a-z0-9_]+", row[1])
                and row[1] not in names and is_hex(row[2]), "Migration lineage is out of order or malformed.")
        names.add(row[1])
    require(rows[0][1] == "p0_baseline" and rows[3][1] == "document_work_scope",
            "Missing the Development baseline lineage.")
    return rows


def source_metadata(root, expected_commit):
    current = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    require(is_hex(current, 40) and current == expected_commit, "The requested source SHA must match the checkout.")
    config = strict_json(read_regular(root / "apps/desktop/src-tauri/tauri.conf.json", MAX_JSON))
    require(config.get("identifier") == APP_ID and config.get("productName") == "Visual Story Studio"
            and config.get("bundle", {}).get("active") is False, "Unexpected Tauri packaging identity.")
    version = config.get("version")
    version_tuple(version)
    rows = validate_lineage(strict_json(read_regular(root / "apps/desktop/tests/development-lineage.json", MAX_JSON)))
    sql = root / "crates/migration-runner/database"
    for index, name, expected in rows:
        path = (sql / "schema_vss_p0_baseline_retrieved_20261115.sql" if index == 1
                else sql / "migrations" / f"{index:03}_{name}.sql")
        require(full_hash(read_regular(path, 8 * 1024 * 1024)) == expected,
                f"Source migration checksum differs from the audited ledger: {name}.")
    return version, rows


def manifest_for(executable, version, commit, rows):
    resource_version, stamp = app_metadata(executable, APP_ID)
    require(resource_version == version, "Executable and checkout product versions disagree.")
    lineage_sha = full_hash(json_bytes(rows))
    require(stamp == f"VSS-PORTABLE-DEV:{commit}:{lineage_sha}".encode("ascii"),
            "The executable stamp does not match this source SHA and migration lineage.")
    return {
        "format": FORMAT, "formatVersion": 1, "appId": APP_ID, "applicationId": APPLICATION_ID,
        "target": TARGET, "productVersion": version, "sourceCommit": commit,
        "executable": {"name": EXE, "bytes": len(executable), "sha256": full_hash(executable)},
        "schema": {"openVersion": len(rows), "oldestUpgradeable": MIN_SCHEMA, "lineage": rows},
        "instructionsSha256": full_hash(PACKAGE_README),
    }


def verify_contents(raw_manifest, executable, instructions, expected_commit=None):
    manifest = strict_json(raw_manifest)
    require(isinstance(manifest, dict), "Missing portable manifest.")
    schema = manifest.get("schema")
    require(isinstance(schema, dict), "Missing migration metadata.")
    rows = validate_lineage(schema.get("lineage"))
    version = manifest.get("productVersion")
    version_tuple(version)
    commit = manifest.get("sourceCommit")
    require(is_hex(commit, 40) and (not expected_commit or expected_commit == commit), "Source commit does not match.")
    canonical = manifest_for(executable, version, commit, rows)
    require(manifest == canonical and raw_manifest == json_bytes(canonical),
            "Package metadata, version, size, executable hash or lineage differs.")
    require(instructions == PACKAGE_README, "Package instructions differ from the Development candidate.")
    return canonical


def verify_archive(path, expected_sha=None, expected_commit=None):
    raw = read_regular(path, MAX_ARCHIVE)
    archive_sha = full_hash(raw)
    require(not expected_sha or archive_sha == expected_sha, "Archive SHA-256 differs from the expected value.")
    with ZipFile(BytesIO(raw), "r") as archive:
        expected = {EXE: MAX_EXE, MANIFEST: MAX_JSON, INSTRUCTIONS: len(PACKAGE_README)}
        members = archive.infolist()
        require(len(members) == len(expected) and {member.filename for member in members} == set(expected)
                and not archive.comment, "Unexpected member, path, duplicate, or comment in the ZIP.")
        payload = {}
        for member in members:
            require(not member.is_dir() and member.compress_type == ZIP_DEFLATED and not member.flag_bits & 1
                    and (member.external_attr >> 16) & 0o170000 == stat.S_IFREG
                    and 0 < member.file_size <= expected[member.filename], "Invalid ZIP member metadata.")
            with archive.open(member) as source:
                payload[member.filename] = source.read(expected[member.filename] + 1)
            require(len(payload[member.filename]) == member.file_size, "ZIP member size disagrees.")
    manifest = verify_contents(payload[MANIFEST], payload[EXE], payload[INSTRUCTIONS], expected_commit)
    return {"archiveSha256": archive_sha, "manifest": manifest}, payload, raw


def write_bytes(path, data):
    with path.open("xb") as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())


def flush_directory(dirpath):
    if os.name != "nt":
        handle = os.open(dirpath, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(handle)
        finally:
            os.close(handle)


def pack(executable, output, commit):
    exe_path = Path(executable)
    require(exe_path.name == EXE, f"Expected the audited application filename {EXE}.")
    version, rows = source_metadata(ROOT, commit)
    exe = read_regular(exe_path, MAX_EXE)
    manifest = manifest_for(exe, version, commit, rows)
    output = Path(output)
    directory_path(output.parent)
    require(output.suffix.lower() == ".zip", "The portable bundle must use the ZIP extension.")
    with tempfile.TemporaryDirectory(prefix=".vss-zip-", dir=output.parent) as folder:
        candidate = Path(folder) / "candidate.zip"
        with ZipFile(candidate, "x", compression=ZIP_DEFLATED, compresslevel=9) as archive:
            for name, data in ((EXE, exe), (MANIFEST, json_bytes(manifest)), (INSTRUCTIONS, PACKAGE_README)):
                entry = ZipInfo(name, (1980, 1, 1, 0, 0, 0))
                entry.create_system = 3
                entry.external_attr = (stat.S_IFREG | (0o755 if name == EXE else 0o644)) << 16
                archive.writestr(entry, data, compress_type=ZIP_DEFLATED, compresslevel=9)
        with candidate.open("rb+") as file:
            os.fsync(file.fileno())
        report, _, _ = verify_archive(candidate, expected_commit=commit)
        os.link(candidate, output)
        flush_directory(output.parent)
    return report



def build_candidate(output, commit, offline):
    require(os.name == "nt" and platform.machine().lower() in ("amd64", "x86_64"),
            "Build the audited portable candidate on Windows x64.")
    require(not subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=all"], cwd=ROOT),
            "Build from a clean checkout so the source stamp identifies the complete input tree.")
    _, rows = source_metadata(ROOT, commit)
    desktop = ROOT / "apps/desktop"
    output = Path(os.path.abspath(output))
    directory_path(output.parent)
    require(not output.exists() and not output.is_symlink(), "The requested ZIP already exists.")
    env = os.environ.copy()
    env.pop("TAURI_CONFIG", None)
    env["RUSTUP_TOOLCHAIN"] = f"1.100.0-{TARGET}"
    env["VSS_DESKTOP_DELIVERY_SHA"] = commit
    env["VSS_DESKTOP_DELIVERY_LINEAGE_SHA"] = full_hash(json_bytes(rows))

    def run(argv, capture=False):
        completed = subprocess.run(argv, cwd=desktop, env=env, check=True,
                                   stdout=subprocess.PIPE if capture else sys.stderr, text=True)
        return completed.stdout.strip() if capture else None

    pnpm = ["cmd.exe", "/d", "/c", "pnpm.cmd"]
    require(run(["node", "--version"], True) == "v22.19.0" and run(pnpm + ["--version"], True) == "11.7.0"
            and run(["rustc", "--version"], True).startswith("rustc 1.100.0 "), "Unexpected Windows toolchain versions.")
    run(pnpm + ["install", "--frozen-lockfile"] + (["--offline"] if offline else []))
    run(pnpm + ["run", "build"])
    with tempfile.TemporaryDirectory(prefix="vss-build-dev-") as work:
        # Cargo can be configured to keep intermediate fingerprints and
        # compiled packages elsewhere. Isolate both roots for this source.
        for key in tuple(env):
            if key.upper() in {"CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"}:
                del env[key]
        env["CARGO_TARGET_DIR"] = work
        env["CARGO_BUILD_BUILD_DIR"] = work
        run(["cargo", "build", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--release", "--target", TARGET]
            + (["--offline"] if offline else []))
        exe = Path(work) / TARGET / "release" / EXE
        return pack(exe, output, commit)

def portable_root(root):
    root = directory_path(root)
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        drive = kernel.GetDriveTypeW
        drive.argtypes = [wintypes.LPCWSTR]
        drive.restype = wintypes.UINT
        require(drive(root.anchor) == 3, "Use a local fixed Windows drive for the portable program directory.")
        volume = kernel.GetVolumeInformationW
        volume.argtypes = [wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD,
                           wintypes.LPDWORD, wintypes.LPDWORD, wintypes.LPDWORD,
                           wintypes.LPWSTR, wintypes.DWORD]
        volume.restype = wintypes.BOOL
        file_system = ctypes.create_unicode_buffer(32)
        known = volume(root.anchor, None, 0, None, None, None, file_system, len(file_system))
        require(known and file_system.value == "NTFS", "Use NTFS for the portable program directory.")
    return root


def init(root):
    root = portable_root(root)
    require(not any(root.iterdir()), "Initialize only an empty directory reserved for portable program files.")
    write_bytes(root / MARKER, json_bytes({"format": FORMAT, "formatVersion": 1, "appId": APP_ID}))
    write_bytes(root / LOCK, b"\0")
    (root / "releases").mkdir()
    flush_directory(root)
    return {"root": str(root), "appId": APP_ID}


@contextmanager
def locked_root(root):
    root = portable_root(root)
    require(strict_json(read_regular(root / MARKER, MAX_JSON)) == {"format": FORMAT, "formatVersion": 1, "appId": APP_ID},
            "The directory has no matching Development portable marker.")
    directory_path(root / "releases")
    before = require_regular(root / LOCK)
    require(before.st_size == 1 and before.st_nlink == 1, "Invalid portable lock file.")
    with (root / LOCK).open("r+b") as lock:
        current = os.fstat(lock.fileno())
        require((current.st_ino, current.st_dev) == (before.st_ino, before.st_dev), "Portable lock identity changed.")
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.lockf(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB, 1)
        yield root


def verify_release(root, release):
    folder = directory_path(root / "releases" / release_key(release))
    require({entry.name for entry in folder.iterdir()} == {EXE, MANIFEST, INSTRUCTIONS, "candidate.zip"},
            "Unexpected staged release content.")
    report, payload, _ = verify_archive(folder / "candidate.zip", expected_sha=release)
    for name, limit in ((EXE, MAX_EXE), (MANIFEST, MAX_JSON), (INSTRUCTIONS, len(PACKAGE_README))):
        require(read_regular(folder / name, limit) == payload[name], "Staged file differs from the verified ZIP.")
    return report["manifest"], folder / EXE


def stage(root, archive, expected_sha):
    release_key(expected_sha)
    report, payload, archive_bytes = verify_archive(archive, expected_sha=expected_sha)
    candidate = report["archiveSha256"]
    with locked_root(root) as root:
        final = root / "releases" / candidate
        if final.exists():
            manifest, _ = verify_release(root, candidate)
            require(manifest == report["manifest"], "Existing candidate differs from the ZIP.")
            return report
        folder = Path(tempfile.mkdtemp(prefix=".stage-", dir=root / "releases"))
        try:
            for name, data in payload.items():
                write_bytes(folder / name, data)
            write_bytes(folder / "candidate.zip", archive_bytes)
            verified = verify_contents(read_regular(folder / MANIFEST, MAX_JSON), read_regular(folder / EXE, MAX_EXE),
                                       read_regular(folder / INSTRUCTIONS, len(PACKAGE_README)))
            require(verified == report["manifest"], "Staged candidate differs from the ZIP.")
            flush_directory(folder)
            os.rename(folder, final)
            flush_directory(final.parent)
        finally:
            if folder.exists():
                shutil.rmtree(folder)
    return report


def read_pointer(root):
    path = root / POINTER
    if not path.exists() and not path.is_symlink():
        return None
    value = strict_json(read_regular(path, MAX_JSON))
    require(isinstance(value, dict) and set(value) == {"format", "appId", "active", "previous"}
            and value["format"] == FORMAT and value["appId"] == APP_ID and is_hex(value["active"])
            and (value["previous"] is None or is_hex(value["previous"]))
            and value["active"] != value["previous"], "Invalid active release pointer.")
    return value


def replace_pointer(source, target):
    if os.name != "nt":
        os.replace(source, target)
        return
    import ctypes
    from ctypes import wintypes
    move = ctypes.WinDLL("kernel32", use_last_error=True).MoveFileExW
    move.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD]
    move.restype = wintypes.BOOL
    # MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH, within one verified volume.
    if not move(str(source), str(target), 0x9):
        raise ctypes.WinError(ctypes.get_last_error())


def swap_pointer(root, active, previous):
    target = root / POINTER
    temporary = root / (".vss-pointer-" + uuid4().hex)
    try:
        write_bytes(temporary, json_bytes({"format": FORMAT, "appId": APP_ID, "active": active, "previous": previous}))
        replace_pointer(temporary, target)
        flush_directory(root)
    finally:
        if temporary.exists():
            temporary.unlink()


def activation_candidate(root, active, candidate):
    replacement, path = verify_release(root, candidate)
    current = None
    if active is not None:
        current = replacement if active == candidate else verify_release(root, active)[0]
    if current is not None:
        old, new = current["schema"]["lineage"], replacement["schema"]["lineage"]
        require(new[:len(old)] == old and version_tuple(replacement["productVersion"]) >= version_tuple(current["productVersion"]),
                "The new release would downgrade or change the approved project lineage.")
    return current, replacement, path


def pointer_sha(pointer):
    return full_hash(json_bytes(pointer))


def preflight(root, candidate):
    with locked_root(root) as root:
        pointer = read_pointer(root)
        active = pointer["active"] if pointer else None
        current, replacement, _ = activation_candidate(root, active, candidate)
        return {
            "activeArchiveSha256": active, "candidateArchiveSha256": candidate,
            "expectedPointerSha256": pointer_sha(pointer),
            "activeExeSha256": current["executable"]["sha256"] if current else None,
            "candidateExeSha256": replacement["executable"]["sha256"],
            "activeOpenVersion": current["schema"]["openVersion"] if current else None,
            "candidateOpenVersion": replacement["schema"]["openVersion"],
            "oldestUpgradeable": replacement["schema"]["oldestUpgradeable"],
            "retainsProgramRollback": current is not None and active != candidate
            and current["schema"]["lineage"] == replacement["schema"]["lineage"],
        }


def select_release(root, requested, rollback=False, expected_pointer=None):
    with locked_root(root) as root:
        pointer = read_pointer(root)
        if expected_pointer is not None:
            require(pointer_sha(pointer) == expected_pointer, "Portable selection changed after preflight.")
        active = pointer["active"] if pointer else None
        candidate = pointer["previous"] if rollback and pointer else requested
        require(candidate is not None, "No previous release is available.")
        if rollback:
            replacement, path = verify_release(root, candidate)
            current_folder = directory_path(root / "releases" / active)
            prior, _, _ = verify_archive(current_folder / "candidate.zip", expected_sha=active)
            require(prior["manifest"]["schema"]["lineage"] == replacement["schema"]["lineage"],
                    "Automatic program rollback requires identical project schema lineage.")
        else:
            _, _, path = activation_candidate(root, active, candidate)
        if active == candidate:
            return {"active": candidate, "previous": pointer["previous"], "executable": str(path)}
        swap_pointer(root, candidate, active)
        return {"active": candidate, "previous": active, "executable": str(path)}


def current_release(root):
    with locked_root(root) as root:
        pointer = read_pointer(root)
        require(pointer is not None, "No active portable release.")
        manifest, path = verify_release(root, pointer["active"])
        return {"active": pointer["active"], "previous": pointer["previous"], "executable": str(path), "manifest": manifest}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    build = sub.add_parser("pack")
    build.add_argument("--exe", required=True)
    build.add_argument("--out", required=True)
    build.add_argument("--commit", required=True)
    native = sub.add_parser("build")
    native.add_argument("--out", required=True)
    native.add_argument("--commit", required=True)
    native.add_argument("--offline", action="store_true")
    verify = sub.add_parser("verify")
    verify.add_argument("zip")
    verify.add_argument("--sha256", type=release_key)
    verify.add_argument("--commit")
    for command in ("init", "current", "rollback"):
        sub.add_parser(command).add_argument("root")
    prepare = sub.add_parser("stage")
    prepare.add_argument("root")
    prepare.add_argument("zip")
    prepare.add_argument("--sha256", required=True, type=release_key)
    for command in ("preflight", "activate"):
        selection = sub.add_parser(command)
        selection.add_argument("root")
        selection.add_argument("sha256", type=release_key)
        if command == "activate":
            selection.add_argument("--expected-pointer-sha256", type=release_key)
    try:
        args = parser.parse_args()
        if args.command == "pack":
            result = pack(args.exe, args.out, args.commit)
        elif args.command == "build":
            result = build_candidate(args.out, args.commit, args.offline)
        elif args.command == "verify":
            result, _, _ = verify_archive(args.zip, args.sha256, args.commit)
        elif args.command == "init":
            result = init(args.root)
        elif args.command == "stage":
            result = stage(args.root, args.zip, args.sha256)
        elif args.command == "preflight":
            result = preflight(args.root, args.sha256)
        elif args.command == "activate":
            result = select_release(args.root, args.sha256, expected_pointer=args.expected_pointer_sha256)
        elif args.command == "rollback":
            result = select_release(args.root, None, rollback=True)
        else:
            result = current_release(args.root)
    except (OSError, ValueError, BadZipFile, RuntimeError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"portable: {error}\n")
    print(json_bytes(result).decode("utf-8"), end="")


if __name__ == "__main__":
    main()
