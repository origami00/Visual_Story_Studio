"""Exercise two verified Development packages in a fresh Windows NTFS directory."""

from contextlib import closing, contextmanager
from importlib.util import module_from_spec, spec_from_file_location
import os
from pathlib import Path
import platform
import sqlite3
import struct
import tempfile

spec = spec_from_file_location("windows_portable", Path(__file__).with_name("windows-portable.py"))
portable = module_from_spec(spec)
spec.loader.exec_module(portable)

EXERCISE_FORMAT = "vss.desktop.development.portable-exercise.v1"
STEPS = (
    "stage-two-verified-releases",
    "read-only-preflight-verifies-candidate",
    "real-windows-lock-rejects-activation",
    "activate-candidate-with-previous-retained",
    "reject-damaged-active-copy",
    "rollback-to-verified-previous-copy",
    "preserve-synthetic-project",
)


def release(archive, digest, commit):
    portable.release_key(digest)
    portable.require(portable.is_hex(commit, 40), "Supply the expected full source commit.")
    report, _, _ = portable.verify_archive(archive, digest, commit)
    manifest = report["manifest"]
    return {
        "archiveSha256": report["archiveSha256"],
        "sourceCommit": manifest["sourceCommit"],
        "exeSha256": manifest["executable"]["sha256"],
        "version": manifest["productVersion"],
        "schema": manifest["schema"]["openVersion"],
        "lineage": manifest["schema"]["lineage"],
    }


def release_pair(previous, candidate):
    portable.require(
        previous["archiveSha256"] != candidate["archiveSha256"]
        and previous["sourceCommit"] != candidate["sourceCommit"]
        and previous["exeSha256"] != candidate["exeSha256"],
        "Use two distinct packaged executables from two recorded source commits.",
    )
    portable.require(previous["lineage"] == candidate["lineage"],
                     "This rollback exercise needs two releases with identical migration lineage.")
    portable.require(portable.version_tuple(previous["version"]) <= portable.version_tuple(candidate["version"]),
                     "The candidate version must be at least the previous version.")


@contextmanager
def hold_pointer(path):
    import ctypes
    from ctypes import wintypes

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                       wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    create.restype = wintypes.HANDLE
    close = kernel.CloseHandle
    close.argtypes = [wintypes.HANDLE]
    close.restype = wintypes.BOOL
    generic_read, share_read, open_existing = 0x80000000, 1, 3
    handle = create(str(path), generic_read, share_read, None, open_existing, 0x00200000, None)
    if handle in (None, ctypes.c_void_p(-1).value):
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        yield
    finally:
        close(handle)


def create_project(project):
    project.mkdir()
    (project / "assets").mkdir()
    (project / "assets" / "synthetic.txt").write_bytes(b"portable candidate test inventory\n")
    database = project / "synthetic.sqlite3"
    with closing(sqlite3.connect(database)) as connection:
        connection.execute(f"PRAGMA application_id={int(portable.APPLICATION_ID, 16)}")
        connection.execute("CREATE TABLE fixture (id INTEGER PRIMARY KEY, body TEXT NOT NULL)")
        connection.execute("INSERT INTO fixture VALUES(1, ?)", ("合成项目：等待重开",))
        connection.commit()


def project_fingerprint(project):
    paths = sorted(item.relative_to(project).as_posix() for item in project.rglob("*") if item.is_file())
    portable.require(paths == ["assets/synthetic.txt", "synthetic.sqlite3"], "The synthetic inventory changed.")
    with closing(sqlite3.connect((project / "synthetic.sqlite3").as_uri() + "?mode=ro&immutable=1", uri=True)) as connection:
        portable.require(connection.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
                         and connection.execute("PRAGMA application_id").fetchone() == (int(portable.APPLICATION_ID, 16),)
                         and connection.execute("SELECT id,body FROM fixture").fetchall() == [(1, "合成项目：等待重开")],
                         "The synthetic SQLite project failed its read-only check.")
    rows = [[name, portable.full_hash(portable.read_regular(project / name, 4 * 1024 * 1024))] for name in paths]
    return portable.full_hash(portable.json_bytes(rows))


def check_current(root, release_info):
    active = portable.current_release(root)
    copy = Path(active["executable"])
    portable.require(active["active"] == release_info["archiveSha256"]
                     and active["manifest"]["sourceCommit"] == release_info["sourceCommit"]
                     and portable.full_hash(portable.read_regular(copy, portable.MAX_EXE)) == release_info["exeSha256"],
                     "The active program differs from the expected package.")
    return copy


def verify_retained(root, release_info):
    archive = root / "releases" / release_info["archiveSha256"] / "candidate.zip"
    portable.require(release(archive, release_info["archiveSha256"], release_info["sourceCommit"]) == release_info,
                     "A retained original archive changed.")


def require_windows():
    portable.require(os.name == "nt" and struct.calcsize("P") == 8
                     and platform.machine().lower() in {"amd64", "x86_64"},
                     "Windows x64 is required for the native candidate exercises.")


def exercise(previous_archive, previous, candidate_archive, candidate):
    require_windows()
    release_pair(previous, candidate)
    with tempfile.TemporaryDirectory(prefix="vss-portable-verification-") as temporary:
        scratch = portable.portable_root(Path(temporary))
        root = scratch / "program"
        root.mkdir()
        portable.init(root)
        project = scratch / "fixture"
        create_project(project)
        initial = project_fingerprint(project)
        old_sha, new_sha = previous["archiveSha256"], candidate["archiveSha256"]
        portable.stage(root, previous_archive, old_sha)
        portable.select_release(root, old_sha)
        old_exe = check_current(root, previous)
        portable.stage(root, candidate_archive, new_sha)
        new_dir = root / "releases" / new_sha
        portable.require(new_dir != old_exe.parent and new_dir.is_dir()
                         and set(item.name for item in (root / "releases").iterdir()) == {old_sha, new_sha},
                         "Both candidates must coexist in separate staged directories.")
        check_current(root, previous)
        pointer = root / portable.POINTER
        before = portable.read_regular(pointer, portable.MAX_JSON)
        plan = portable.preflight(root, new_sha)
        portable.require(plan["activeArchiveSha256"] == old_sha and plan["candidateArchiveSha256"] == new_sha
                         and plan["candidateExeSha256"] == candidate["exeSha256"]
                         and plan["retainsProgramRollback"]
                         and portable.read_regular(pointer, portable.MAX_JSON) == before,
                         "Read-only program preflight changed the pointer or reported unexpected candidates.")
        with hold_pointer(pointer):
            try:
                portable.select_release(root, new_sha, expected_pointer=plan["expectedPointerSha256"])
            except OSError as error:
                code = getattr(error, "winerror", None)
                portable.require(code in {5, 32}, "The Windows file-sharing guard did not produce the expected failure.")
            else:
                raise portable.PackageError("Activation unexpectedly replaced the locked Windows pointer.")
        portable.require(portable.read_regular(pointer, portable.MAX_JSON) == before,
                         "The failed activation changed the current release.")
        check_current(root, previous)
        portable.require(project_fingerprint(project) == initial, "The synthetic project changed during failed activation.")

        selected = portable.select_release(root, new_sha, expected_pointer=plan["expectedPointerSha256"])
        portable.require(selected["previous"] == old_sha, "Activation failed to retain the previous candidate.")
        new_copy = check_current(root, candidate)
        portable.require(project_fingerprint(project) == initial, "The synthetic project changed during activation.")
        portable.require(new_copy.parent == new_dir, "Activation left the separate staged directory.")
        with new_copy.open("r+b") as staged:
            staged.write(b"\x00")
            staged.flush()
            os.fsync(staged.fileno())
        try:
            portable.current_release(root)
        except portable.PackageError:
            pass
        else:
            raise portable.PackageError("The damaged staged binary was reported as valid.")
        verify_retained(root, candidate)
        portable.require(project_fingerprint(project) == initial, "The staged damage affected the synthetic project.")
        rollback = portable.select_release(root, None, rollback=True)
        portable.require(rollback["active"] == old_sha and rollback["previous"] == new_sha,
                         "Program rollback did not restore the verified previous candidate.")
        check_current(root, previous)
        verify_retained(root, previous)
        after = project_fingerprint(project)
        portable.require(after == initial, "The synthetic project changed during program rollback.")
    return {
        "format": EXERCISE_FORMAT, "platform": portable.TARGET, "filesystem": "NTFS",
        "candidate": candidate, "previous": previous, "checks": list(STEPS), "shareViolation": code,
        "syntheticProjectBefore": initial, "syntheticProjectAfter": after,
    }
