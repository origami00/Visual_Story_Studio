"""Build and exercise program-only Development setup fixtures."""

from contextlib import contextmanager
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

from candidate_exercise import create_project, portable, project_fingerprint, release, require_windows

FORMAT = "vss.desktop.development.fixture-setup.v1"
EVIDENCE_FORMAT = "vss.desktop.development.fixture-install-exercise.v1"
SETUP = "vss-development-fixture-setup.exe"
RECEIPT = "fixture-setup.json"
TEMPLATE = Path(__file__).with_name("development-fixture-setup.nsi")
COMPILER_VERSION = "v3.13"
MAX_SETUP = portable.MAX_ARCHIVE + 8 * 1024 * 1024
MAX_COMPILER = 64 * 1024 * 1024


def installer_plan(archive, expected_sha, commit):
    candidate = release(archive, expected_sha, commit)
    recipe = portable.read_regular(TEMPLATE, portable.MAX_JSON)
    fixture_id = portable.full_hash(b"vss-development-setup-v1\0" + bytes.fromhex(expected_sha))[:32]
    return {
        "format": FORMAT, "appId": portable.APP_ID, "applicationId": portable.APPLICATION_ID,
        "scope": "synthetic-program-only",
        "applicationTarget": portable.TARGET, "context": "Development",
        "fixtureId": fixture_id, "recipeSha256": portable.full_hash(recipe),
        "compilerVersion": COMPILER_VERSION, "candidate": candidate,
    }


def build_installer(archive, expected_sha, commit, compiler, compiler_sha, output):
    require_windows()
    plan = installer_plan(archive, expected_sha, commit)
    portable.release_key(compiler_sha)
    compiler = Path(compiler).absolute()
    portable.require(compiler.name.lower() == "makensis.exe", "Use preinstalled MakeNSIS v3.13 from a trusted distribution.")
    portable.require(portable.full_hash(portable.read_regular(compiler, MAX_COMPILER)) == compiler_sha,
                     "MakeNSIS does not match its independently recorded executable digest.")
    compiler_env = {key: value for key, value in os.environ.items() if key.upper() not in {"NSISDIR", "NSISCONFDIR"}}
    version = subprocess.run([str(compiler), "/VERSION"], env=compiler_env, check=True,
                             capture_output=True, text=True, timeout=15)
    portable.require(version.stdout.strip() == COMPILER_VERSION, "Use MakeNSIS v3.13.")
    output = Path(output).absolute()
    parent = portable.portable_root(output.parent)
    portable.require(not output.exists() and not output.is_symlink(), "Choose a new installer artifact directory.")
    with tempfile.TemporaryDirectory(prefix=".vss-setup-build-", dir=parent) as temporary:
        work = Path(temporary)
        recipe = portable.read_regular(TEMPLATE, portable.MAX_JSON)
        portable.require(portable.full_hash(recipe) == plan["recipeSha256"], "Setup recipe changed.")
        archive_bytes = portable.read_regular(Path(archive), portable.MAX_ARCHIVE)
        portable.require(portable.full_hash(archive_bytes) == expected_sha, "Input ZIP changed after verification.")
        portable.write_bytes(work / TEMPLATE.name, recipe)
        portable.write_bytes(work / "candidate.zip", archive_bytes)
        subprocess.run([
            str(compiler), "/V2", "/WX", "/NOCONFIG", f"/DVSS_SETUP_ID={plan['fixtureId']}",
            f"/DVSS_SETUP_VERSION={plan['candidate']['version']}.0", TEMPLATE.name,
        ], cwd=work, env=compiler_env, stdout=sys.stderr, check=True, timeout=300)
        portable.require(portable.full_hash(portable.read_regular(compiler, MAX_COMPILER)) == compiler_sha,
                         "MakeNSIS changed while building the setup artifact.")
        data = portable.read_regular(work / SETUP, MAX_SETUP)
        fact = setup_identity(data)
        receipt = {**plan, "compilerExeSha256": compiler_sha, "installer": fact}
        published = work / "approved-files"
        published.mkdir()
        portable.write_bytes(published / SETUP, data)
        portable.write_bytes(published / RECEIPT, portable.json_bytes(receipt))
        os.rename(published, output)
    return receipt


def setup_identity(data):
    portable.require(len(data) >= 64 and data[:2] == b"MZ", "Expected a Windows setup executable.")
    header = struct.unpack_from("<I", data, 0x3C)[0]
    portable.require(64 <= header <= len(data) - 94 and data[header:header + 4] == b"PE\0\0",
                     "The setup executable has no complete PE header.")
    machine, sections = struct.unpack_from("<HH", data, header + 4)
    optional_size = struct.unpack_from("<H", data, header + 20)[0]
    optional = header + 24
    portable.require(70 <= optional_size <= len(data) - optional and sections > 0,
                     "The setup executable has an incomplete optional header.")
    magic = struct.unpack_from("<H", data, optional)[0]
    subsystem = struct.unpack_from("<H", data, optional + 68)[0]
    portable.require((machine, magic) in {(0x14C, 0x10B), (0x8664, 0x20B)} and subsystem == 2,
                     "Expected an x86 or x64 Windows GUI setup executable.")
    return {"file": SETUP, "size": len(data), "sha256": portable.full_hash(data)}


def verify_installer(directory, setup_sha, plan):
    portable.release_key(setup_sha)
    directory = portable.directory_path(directory)
    portable.require({item.name for item in directory.iterdir()} == {SETUP, RECEIPT},
                     "Expected only the installer and its exact receipt.")
    data = portable.read_regular(directory / SETUP, MAX_SETUP)
    actual = setup_identity(data)
    portable.require(actual["sha256"] == setup_sha, "The installer differs from its separately recorded digest.")
    receipt = portable.strict_json(portable.read_regular(directory / RECEIPT, portable.MAX_JSON))
    portable.require(isinstance(receipt, dict) and portable.is_hex(receipt.get("compilerExeSha256"))
                     and receipt == {**plan, "compilerExeSha256": receipt["compilerExeSha256"], "installer": actual},
                     "The setup receipt differs from the expected Development source, lineage or payload.")
    return data


def fixture_snapshot(root):
    root = portable.directory_path(root)
    root_info = root.lstat()
    result = {".": {"fileId": [root_info.st_dev, root_info.st_ino]}}
    for folder, child_dirs, names in os.walk(root, followlinks=False):
        folder = portable.directory_path(folder)
        for child in sorted(child_dirs):
            path = portable.directory_path(folder / child)
            info = path.lstat()
            result[path.relative_to(root).as_posix() + "/"] = {"fileId": [info.st_dev, info.st_ino]}
        for name in sorted(names):
            path = folder / name
            info = portable.require_regular(path)
            data = portable.read_regular(path, 16 * 1024 * 1024)
            result[path.relative_to(root).as_posix()] = {
                "fileId": [info.st_dev, info.st_ino], "sha256": portable.full_hash(data),
            }
    return result


def retire_program(program, retired, expected):
    portable.require(program.parent == retired.parent and program.name == "program" and retired.name == "retired",
                     "Retirement is restricted to the program slot of the synthetic exercise.")
    portable.require(not retired.exists() and not retired.is_symlink(), "The synthetic retirement slot must be new.")
    with portable.locked_root(program) as root:
        portable.require({path.name for path in root.iterdir()} == {
            portable.MARKER, portable.LOCK, portable.POINTER, "releases",
        }, "Unexpected files under the program directory.")
        releases = {entry.name for entry in (root / "releases").iterdir()}
        portable.require(releases == set(expected), "Unexpected staged program release.")
        for sha in sorted(releases):
            portable.verify_release(root, sha)
        pointer = portable.read_pointer(root)
        portable.require(pointer is not None and {pointer["active"], pointer["previous"]} == releases,
                         "Unexpected program selection during uninstall.")
    os.rename(program, retired)
    portable.require(not program.exists(), "The old program path remains visible after retirement.")
    portable.current_release(retired)


def exercise_program(root, previous_archive, previous, candidate_archive, candidate, protected):
    portable.require(previous["archiveSha256"] != candidate["archiveSha256"]
                     and previous["exeSha256"] != candidate["exeSha256"]
                     and previous["sourceCommit"] != candidate["sourceCommit"],
                     "Use independently recorded previous and candidate releases.")
    protected_before = fixture_snapshot(protected)
    program, retired = root / "program", root / "retired"
    program.mkdir()
    portable.init(program)
    old_sha, new_sha = previous["archiveSha256"], candidate["archiveSha256"]
    portable.stage(program, previous_archive, old_sha)
    first = portable.preflight(program, old_sha)
    portable.select_release(program, old_sha, expected_pointer=first["expectedPointerSha256"])
    portable.require(fixture_snapshot(protected) == protected_before, "Initial installation changed protected data.")
    portable.stage(program, candidate_archive, new_sha)
    upgrade = portable.preflight(program, new_sha)
    portable.require(upgrade["activeArchiveSha256"] == old_sha, "The existing program selection was lost.")
    portable.select_release(program, new_sha, expected_pointer=upgrade["expectedPointerSha256"])
    portable.require(fixture_snapshot(protected) == protected_before, "Program upgrade changed protected data.")
    if previous["lineage"] == candidate["lineage"]:
        rolled_back = portable.select_release(program, None, rollback=True)
        portable.require(rolled_back["active"] == old_sha, "The same-lineage program rollback failed.")
        rollback = "same-lineage-restored"
    else:
        try:
            portable.select_release(program, None, rollback=True)
        except portable.PackageError as error:
            portable.require("identical project schema lineage" in str(error), "Rollback failed for an unexpected reason.")
            portable.require(portable.current_release(program)["active"] == new_sha,
                             "A rejected rollback changed the active program.")
        else:
            raise portable.PackageError("A cross-lineage rollback unexpectedly succeeded.")
        rollback = "cross-lineage-refused"
    retire_program(program, retired, [old_sha, new_sha])
    after = fixture_snapshot(protected)
    portable.require(after == protected_before, "Program retirement altered protected data or file identity.")
    return {
        "rollback": rollback, "programPathRemoved": True,
        "protectedEntries": len(after), "protectedBefore": protected_before, "protectedAfter": after,
    }


@contextmanager
def hold_intake(path):
    import ctypes
    from ctypes import wintypes

    path = portable.portable_root(path)
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    open_handle = kernel.CreateFileW
    open_handle.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                            wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    open_handle.restype = wintypes.HANDLE
    close = kernel.CloseHandle
    close.argtypes = [wintypes.HANDLE]
    close.restype = wintypes.BOOL
    handles = []
    try:
        # Hold the disposable directory and its immediate parent against rename
        # or deletion while the audited NSIS child writes its exclusive payload.
        for folder in (path.parent, path):
            handle = open_handle(str(folder), 0, 3, None, 3, 0x0220_0000, None)
            if handle in (None, ctypes.c_void_p(-1).value):
                raise ctypes.WinError(ctypes.get_last_error())
            handles.append(handle)
        portable.portable_root(path)
        yield
    finally:
        for handle in reversed(handles):
            close(handle)


def intake_archive(scratch, data, plan, role, override):
    program = scratch / (role + "-setup.exe")
    portable.write_bytes(program, data)
    root = scratch / ("vss-development-setup-" + plan["fixtureId"])
    root.mkdir()
    expected = plan["candidate"]
    args = [str(program), "/S", f"/D={override}"]
    env = {**os.environ, "TEMP": str(scratch), "TMP": str(scratch)}
    with hold_intake(root):
        early_request = subprocess.run(args, cwd=scratch, env=env, stdout=sys.stderr, timeout=90)
        portable.require(unsigned_request.returncode == 17 and not any(root.iterdir()),
                         "The installer wrote files before the synthetic readiness record.")
        portable.write_bytes(root / ".vss-ready", plan["fixtureId"].encode("ascii"))
        subprocess.run(args, cwd=scratch, env=env, stdout=sys.stderr, check=True, timeout=90)
        archive = root / "candidate.zip"
        portable.require(release(archive, expected["archiveSha256"], expected["sourceCommit"]) == expected,
                         "Installer output differs from the exact portable input.")
        retry = subprocess.run(args, cwd=scratch, env=env, stdout=sys.stderr, timeout=90)
        portable.require(retry.returncode == 17 and release(archive, expected["archiveSha256"], expected["sourceCommit"]) == expected,
                         "A repeated intake changed the published archive.")
    return archive


def create_protected_fixture(root):
    root.mkdir()
    project = root / "project"
    create_project(project)
    registration = root / "registration"
    registration.mkdir()
    portable.write_bytes(registration / "binding.json", portable.json_bytes({
        "environment": "synthetic-development", "project": "fixture", "generation": 3,
    }))
    backup = root / "preservation"
    backup.mkdir()
    data = portable.read_regular(project / "synthetic.sqlite3", 16 * 1024 * 1024)
    portable.write_bytes(backup / "database.sqlite", data)
    portable.write_bytes(backup / "manifest.json", portable.json_bytes({"sha256": portable.full_hash(data)}))
    portable.write_bytes(root / "unresolved-journal.bin", b"synthetic recovery evidence")
    return root


def exercise_installers(previous, candidate):
    """Each tuple contains the verified ZIP, its digest/commit, bundle and installer SHA."""
    require_windows()
    previous_plan = installer_plan(*previous[:3])
    candidate_plan = installer_plan(*candidate[:3])
    old_binary = verify_installer(previous[3], previous[4], previous_plan)
    new_binary = verify_installer(candidate[3], candidate[4], candidate_plan)
    portable.require(previous[4] != candidate[4] and previous_plan["fixtureId"] != candidate_plan["fixtureId"],
                     "Use two independent fixture installers.")
    with tempfile.TemporaryDirectory(prefix="vss-development-install-exercise-") as temporary:
        scratch = portable.portable_root(Path(temporary))
        protected = create_protected_fixture(scratch / "protected")
        before = fixture_snapshot(protected)
        project_before = project_fingerprint(protected / "project")
        old_archive = intake_archive(scratch, old_binary, previous_plan, "previous", protected)
        new_archive = intake_archive(scratch, new_binary, candidate_plan, "candidate", protected)
        portable.require(fixture_snapshot(protected) == before, "A setup intake changed the protected test data.")
        lifecycle = exercise_program(scratch, old_archive, previous_plan["candidate"],
                                     new_archive, candidate_plan["candidate"], protected)
        project_after = project_fingerprint(protected / "project")
        portable.require(project_before == project_after, "The synthetic SQLite project changed.")
    return {
        "format": EVIDENCE_FORMAT, "platform": portable.TARGET, "filesystem": "NTFS",
        "previous": previous_plan["candidate"], "candidate": candidate_plan["candidate"],
        "previousInstallerSha256": previous[4], "candidateInstallerSha256": candidate[4],
        "setupChecks": ["missing-readiness-refused", "external-destination-ignored",
                        "exact-archive-published", "duplicate-intake-refused"],
        "projectBefore": project_before, "projectAfter": project_after, "lifecycle": lifecycle,
    }
