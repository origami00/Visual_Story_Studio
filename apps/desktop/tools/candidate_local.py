"""Offline, platform-specific entry point for the existing candidate checks."""

import os
from hashlib import file_digest
from pathlib import Path
import platform
import re
import shutil
import sqlite3
import subprocess
import sys
import time
from zipfile import BadZipFile

from candidate_evidence import exercise_proof, read_proof, runtime_proof, validate
from candidate_exercise import portable, release, release_pair, require_windows

FORMAT = "vss.desktop.development.local-candidate.v1"
TOOL = Path(__file__).with_name("windows-candidate-verification.py")
STATIC_STEPS = (
    "package-tools", "web-typecheck", "web-tests", "web-build", "rust-format",
    "desktop-services", "migration-runner", "large-project-native", "large-project-browser",
)
REUSABLE_STEPS = ("package-tools", "web-typecheck", "web-tests", "rust-format", "desktop-services", "migration-runner")
RELEASE_STEPS = ("candidate-archive", "portable-rollback", "packaged-runtime", "owner-review")
WINDOWS_STEPS = RELEASE_STEPS + ("windows-extensions",)
OPTIONAL_STEPS = ("windows-cross-check",)
ALL_STEPS = STATIC_STEPS + OPTIONAL_STEPS + WINDOWS_STEPS
MAX_LOG = 24 * 1024 * 1024
RUST = ("rustup", "run", "1.100.0", "cargo")
NATIVE_TARGET = ("--target", portable.TARGET)


def add_arguments(parser):
    parser.add_argument("--commit", required=True, help="Full SHA of the clean source checkout.")
    parser.add_argument("--evidence", required=True, type=Path, help="New directory for local logs and report.json.")
    parser.add_argument("--cargo-target", type=Path, help="Existing cache parent. Each source checkout and commit uses an isolated child.")
    parser.add_argument("--only", action="append", choices=ALL_STEPS, help="Run these steps and mark all others skipped.")
    parser.add_argument("--reuse", type=Path, help="Prior local evidence directory from the same checkout and tools.")
    parser.add_argument("--reuse-step", action="append", choices=REUSABLE_STEPS,
                        help="Reuse only the selected portable checks; repeat to select more.")
    parser.add_argument("--windows-cross-check", action="store_true", help="Run the Linux GNU cross-compile check.")
    parser.add_argument("--require-windows", action="store_true", help="Fail unless all Windows acceptance steps pass.")
    for role in ("candidate", "previous"):
        parser.add_argument(f"--{role}-zip", type=Path)
        parser.add_argument(f"--{role}-sha256", type=portable.release_key)
        if role == "previous":
            parser.add_argument("--previous-commit")
    parser.add_argument("--legacy-exe", type=Path)
    parser.add_argument("--legacy-exe-sha256", type=portable.release_key)
    parser.add_argument("--exercise-report", type=Path, help="Revalidate an existing native rollback record.")
    parser.add_argument("--runtime-evidence", type=Path, help="Revalidate existing exact-binary Windows evidence.")
    parser.add_argument("--manual-review", type=Path)
    parser.add_argument("--with-extensions", action="store_true", help="Run the additional Windows window and CLI evidence group.")
    parser.add_argument("--extension-evidence", type=Path, help="Revalidate an existing Windows extension evidence group.")


def check_checkout(root, commit):
    portable.require(portable.is_hex(commit, 40), "Use the full source commit SHA.")
    state = subprocess.check_output(
        ["git", "status", "--porcelain", "--untracked-files=normal"], cwd=root, text=True,
    )
    portable.require(not state.strip(), "Local candidate validation requires a clean source checkout.")
    return portable.source_metadata(root, commit)


def candidate_cache(parent, root, commit):
    """Cargo may otherwise reuse same-package binaries between checkouts.

    Archive timestamps can be older than the last build. Keep both final and
    intermediate artifacts keyed by source location and immutable commit.
    """
    portable.require(portable.is_hex(commit, 40), "Expected full source SHA for build cache.")
    base = portable.directory_path(parent)
    scope = portable.full_hash(portable.json_bytes({
        "checkout": str(portable.directory_path(root)), "commit": commit,
    }))
    return portable.directory_path(base / ("vss-" + scope[:32]), allow_missing_last=True)


def offline_env(cargo_target):
    return {
        **{key: value for key, value in os.environ.items() if key.upper() not in {
            "VSS_SERVICE_RUNNER", "CARGO_BUILD_TARGET_DIR", "CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
        }},
        "CARGO_TARGET_DIR": str(cargo_target),
        "CARGO_BUILD_BUILD_DIR": str(cargo_target),
        "CARGO_NET_OFFLINE": "true",
        "CARGO_INCREMENTAL": "0",
        "CARGO_PROFILE_DEV_DEBUG": "0",
        "CARGO_PROFILE_TEST_DEBUG": "0",
        "COREPACK_ENABLE_NETWORK": "0",
        "npm_config_offline": "true",
        "npm_config_manage_package_manager_versions": "false",
        "RUSTUP_TOOLCHAIN": "1.100.0",
    }


def existing_tool(args, cwd, env):
    try:
        call = subprocess.run(args, cwd=cwd, env=env, check=True, capture_output=True, text=True, timeout=15)
    except (OSError, subprocess.SubprocessError):
        return None
    return call.stdout.strip()[:500]


def command_plan(ctx):
    host_windows = ctx["windows"]
    native = NATIVE_TARGET if host_windows else ()
    npm = ("cmd.exe", "/d", "/c", "pnpm.cmd") if host_windows else ("pnpm",)
    desktop = ("--manifest-path", "src-tauri/Cargo.toml")
    runner = ("--manifest-path", "../../crates/migration-runner/Cargo.toml")
    cargo_test = RUST + ("test", "--offline", "--locked") + native
    fmt = RUST + ("fmt",)
    yield "package-tools", (sys.executable, "-B", "-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py"), ("python",)
    yield "web-typecheck", npm + ("typecheck",), ("node", "pnpm")
    yield "web-tests", npm + ("test",), ("node", "pnpm")
    yield "web-build", npm + ("build",), ("node", "pnpm")
    yield "rust-format", fmt + desktop + ("--", "--check"), ("cargo",)
    yield "desktop-services", cargo_test + desktop, ("cargo",)
    # The crash fixtures spawn and kill subprocesses while holding SQLite and
    # project handles. Schedule each fixture independently on the local runner.
    yield "migration-runner", cargo_test + runner + (
        "--features", "desktop-development-story", "--", "--test-threads=1",
    ), ("cargo",)
    yield "large-project-native", cargo_test + desktop + (
        "large_project_tests::native_profile", "--", "--ignored", "--exact", "--nocapture",
    ), ("cargo",)
    yield "large-project-browser", ("node", "tests/large-project-flow.mjs"), ("node", "pnpm", "cargo")
    yield "windows-cross-check", RUST + (
        "check", "--offline", "--locked", "--target", "x86_64-pc-windows-gnu", "--all-targets",
    ) + desktop, ("cargo",)


def skipped(reason):
    return {"status": "skipped", "reason": reason}


def capture(ctx, name, action, key=None):
    log = ctx["out"] / f"{name}.log"
    started = time.monotonic()
    result = {"status": "passed"}
    with log.open("xb") as stream:
        stream.write(f"{name}\n".encode("utf-8"))
        stream.flush()
        try:
            action(stream)
        except (OSError, ValueError, RuntimeError, BadZipFile, subprocess.SubprocessError) as error:
            result = {"status": "failed", "reason": str(error)}
            stream.write(f"\n{error}\n".encode("utf-8", errors="replace"))
    result["durationMs"] = round((time.monotonic() - started) * 1000)
    with log.open("rb") as stream:
        result["logSha256"] = file_digest(stream, "sha256").hexdigest()
    if key is not None:
        result["inputSha256"] = key
    return result


def command(ctx, args, stream):
    stream.write(portable.json_bytes({"argv": list(args)}))
    stream.flush()
    subprocess.run(args, cwd=ctx["desktop"], env=ctx["env"], stdin=subprocess.DEVNULL,
                   stdout=stream, stderr=subprocess.STDOUT, check=True, timeout=5400)


def tracked_test_config(ctx):
    names = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "src", "tests"], cwd=ctx["desktop"],
    ).decode("utf-8").split("\0")
    tests = [name for name in names if re.search(r"\.(?:test|spec)\.[cm]?[jt]sx?$", name)]
    portable.require(tests and all(re.fullmatch(r"(?:src|tests)/[A-Za-z0-9_./-]+", name) for name in tests),
                     "Tracked Vitest paths must be explicit, nonempty source paths.")
    config = ctx["out"] / "vitest-tracked.mjs"
    portable.write_bytes(config, b"export default " + portable.json_bytes({
        "root": str(ctx["desktop"]), "test": {"include": tests},
    }))
    return config


def run_static_step(ctx, name, cmd, stream):
    if name == "web-tests":
        cmd = (*cmd, "--config", str(tracked_test_config(ctx)))
    command(ctx, cmd, stream)


def reuse_step(ctx, name, key, previous, directory):
    if previous is None:
        return None
    old = previous.get("steps", {}).get(name)
    if (not isinstance(old, dict) or old.get("status") not in {"passed", "reused"}
            or old.get("inputSha256") != key or not portable.is_hex(old.get("logSha256"))):
        return None
    try:
        data = portable.read_regular(directory / f"{name}.log", MAX_LOG)
        if portable.full_hash(data) != old["logSha256"]:
            return None
        portable.write_bytes(ctx["out"] / f"{name}.log", data)
    except (OSError, ValueError, RuntimeError):
        return None
    return {"status": "reused", "inputSha256": key, "logSha256": old["logSha256"]}


def static_steps(ctx, args, report):
    selected = set(args.only or ALL_STEPS)
    reusable = set(args.reuse_step or REUSABLE_STEPS)
    previous = None
    if args.reuse is not None:
        previous, _ = read_proof(args.reuse / "report.json")
        if previous.get("format") != FORMAT or not isinstance(previous.get("steps"), dict):
            previous = None
    if args.windows_cross_check:
        selected.add("windows-cross-check")
    for name, cmd, needs in command_plan(ctx):
        if name not in selected:
            report["steps"][name] = skipped("not selected")
            continue
        if name == "windows-cross-check" and (
            platform.system() != "Linux" or not args.windows_cross_check and name not in (args.only or ())
        ):
            report["steps"][name] = skipped("opt-in Linux compile-only check")
            continue
        missing = [tool for tool in needs if not report["tools"].get(tool)]
        if missing:
            report["steps"][name] = skipped("missing preinstalled tools: " + ", ".join(missing))
            continue
        key = portable.full_hash(portable.json_bytes({
            "format": FORMAT, "source": report["source"], "host": report["host"],
            "tools": {tool: report["tools"][tool] for tool in needs},
            "argv": cmd, "checkout": str(ctx["root"]),
            "browser": ctx["env"].get("CHROMIUM_PATH") or ctx["env"].get("VSS_EDGE_PATH"),
            "largeProjectScale": ctx["env"].get("VSS_LARGE_PROJECT_SCALE"),
        }))
        reused = reuse_step(ctx, name, key, previous, args.reuse) if name in reusable else None
        report["steps"][name] = reused or capture(
            ctx, name, lambda stream: run_static_step(ctx, name, cmd, stream), key,
        )


def action_command(ctx, action, flags, stream):
    command(ctx, (sys.executable, "-B", str(TOOL), action, *map(str, flags)), stream)


def package_flags(role, archive, digest, commit):
    return (f"--{role}-zip", archive.resolve(), f"--{role}-sha256", digest, f"--{role}-commit", commit)


def package_steps(ctx, args, report):
    steps = report["steps"]
    selected = set(args.only or ALL_STEPS)
    if selected.intersection(WINDOWS_STEPS):
        selected.add("candidate-archive")
    for name in WINDOWS_STEPS:
        steps[name] = skipped("not selected" if name not in selected else "required input or prerequisite unavailable")
        if name in selected and not ctx["windows"] and name != "candidate-archive":
            steps[name] = skipped("a Windows x64 NTFS host is required")
    if "candidate-archive" not in selected:
        return
    if args.candidate_zip is None:
        steps["candidate-archive"] = skipped("supply the exact Development candidate ZIP and independently recorded SHA-256")
        return

    def check_archive(stream):
        candidate = release(args.candidate_zip, args.candidate_sha256, args.commit)
        portable.require(candidate["lineage"] == report["source"]["lineage"]
                         and candidate["version"] == report["source"]["productVersion"],
                         "Packaged version or migration lineage differs from the source checkout.")
        report["candidate"] = candidate
        stream.write(portable.json_bytes(candidate))

    steps["candidate-archive"] = capture(ctx, "candidate-archive", check_archive)
    if steps["candidate-archive"]["status"] != "passed":
        return
    if not ctx["windows"]:
        return
    candidate = report["candidate"]
    candidate_flags = package_flags("candidate", args.candidate_zip, args.candidate_sha256, args.commit)
    exercise_path = args.exercise_report or ctx["out"] / "portable-exercise.json"
    runtime_path = args.runtime_evidence or ctx["out"] / "runtime"
    if "portable-rollback" in selected and args.previous_zip is not None:
        def check_rollback(stream):
            if args.exercise_report is None:
                flags = package_flags("previous", args.previous_zip, args.previous_sha256, args.previous_commit)
                action_command(ctx, "exercise", (*candidate_flags, *flags, "--out", exercise_path), stream)
            previous = release(args.previous_zip, args.previous_sha256, args.previous_commit)
            release_pair(previous, candidate)
            stream.write(portable.json_bytes({"exerciseSha256": exercise_proof(exercise_path, previous, candidate)}))
        steps["portable-rollback"] = capture(ctx, "portable-rollback", check_rollback)
    if "packaged-runtime" in selected and args.legacy_exe_sha256 and (args.legacy_exe or args.runtime_evidence):
        def check_runtime(stream):
            if args.runtime_evidence is None:
                action_command(ctx, "runtime", (*candidate_flags, "--legacy-exe", args.legacy_exe.resolve(),
                               "--legacy-exe-sha256", args.legacy_exe_sha256, "--runtime-evidence", runtime_path), stream)
            reports, independent = runtime_proof(runtime_path, candidate, args.legacy_exe_sha256)
            stream.write(portable.json_bytes({"runtimeReports": reports, "independentVerification": independent}))
        steps["packaged-runtime"] = capture(ctx, "packaged-runtime", check_runtime)
    if ("owner-review" in selected and args.manual_review is not None
            and all(steps[name]["status"] == "passed" for name in ("portable-rollback", "packaged-runtime"))):
        def check_owner_review(stream):
            previous = release(args.previous_zip, args.previous_sha256, args.previous_commit)
            verdict = validate(previous, candidate, exercise_path, runtime_path, args.manual_review, args.legacy_exe_sha256)
            stream.write(portable.json_bytes(verdict))
        steps["owner-review"] = capture(ctx, "owner-review", check_owner_review)
    if "windows-extensions" in selected and (args.with_extensions or args.extension_evidence):
        extension_path = args.extension_evidence or ctx["out"] / "extensions"

        def check_extensions(stream):
            if args.extension_evidence is None:
                smoke = ctx["desktop"] / "tests" / "writing-smoke.mjs"
                portable.require("cli-chapter-structure" in smoke.read_text(encoding="utf-8"),
                                 "This source checkout lacks the native CLI chapter structure exercise.")
                action_command(ctx, "runtime", (*candidate_flags, "--group", "extensions",
                               "--runtime-evidence", extension_path), stream)
            reports, _ = runtime_proof(extension_path, candidate, None, group="extensions")
            stream.write(portable.json_bytes({"runtimeReports": reports}))

        steps["windows-extensions"] = capture(ctx, "windows-extensions", check_extensions)
    elif "windows-extensions" in selected:
        steps["windows-extensions"] = skipped("supply --with-extensions or an existing --extension-evidence directory")


def admission(report):
    blockers = []
    if not report["host"]["windowsX64"]:
        blockers.append("Windows x64 host required")
    for name in STATIC_STEPS + WINDOWS_STEPS:
        status = report["steps"][name]["status"]
        required_pass = {"passed"} if name in WINDOWS_STEPS else {"passed", "reused"}
        if status not in required_pass:
            blockers.append(f"{name}: {status}")
    return {
        "eligible": not blockers, "blockers": blockers,
        "releaseEvidenceComplete": all(report["steps"][name]["status"] == "passed" for name in RELEASE_STEPS),
        "extensionEvidenceComplete": report["steps"]["windows-extensions"]["status"] == "passed",
    }


def validate_args(args):
    portable.require((args.candidate_zip is None) == (args.candidate_sha256 is None),
                     "Supply the candidate ZIP and SHA-256 together.")
    previous = (args.previous_zip, args.previous_sha256, args.previous_commit)
    portable.require(all(previous) or not any(previous), "Supply the previous ZIP, SHA-256 and full source commit together.")
    portable.require(not args.reuse_step or args.reuse, "--reuse-step needs an earlier --reuse directory.")
    portable.require(not (args.legacy_exe or args.runtime_evidence) or args.legacy_exe_sha256,
                     "The legacy EXE SHA-256 is required to run or import Windows runtime evidence.")
    portable.require(not args.cargo_target or args.cargo_target.is_dir(),
                     "The explicitly selected Cargo cache must already exist.")


def local(args):
    validate_args(args)
    root = portable.ROOT
    version, lineage = check_checkout(root, args.commit)
    out = portable.directory_path(args.evidence, allow_missing_last=True)
    portable.require(not out.is_relative_to(root), "Put generated evidence outside the source checkout.")
    out.mkdir()
    windows = True
    try:
        require_windows()
    except portable.PackageError:
        windows = False
    cargo_target = candidate_cache(args.cargo_target, root, args.commit) if args.cargo_target else out / "cargo-target"
    desktop = root / "apps" / "desktop"
    env = offline_env(cargo_target)
    if not windows and "CHROMIUM_PATH" not in env and shutil.which("chromium"):
        env["CHROMIUM_PATH"] = shutil.which("chromium")
    ctx = {"root": root, "desktop": desktop, "out": out, "env": env, "windows": windows}
    npm = ("cmd.exe", "/d", "/c", "pnpm.cmd") if windows else ("pnpm",)
    report = {
        "format": FORMAT, "source": {
            "commit": args.commit, "productVersion": version, "schemaVersion": len(lineage),
            "lineage": lineage, "lineageSha256": portable.full_hash(portable.json_bytes(lineage)),
        },
        "host": {"os": platform.system(), "release": platform.release(), "machine": platform.machine(), "windowsX64": windows},
        "tools": {
            "python": platform.python_version(), "sqlite": sqlite3.sqlite_version,
            "node": existing_tool(("node", "--version"), desktop, env),
            "pnpm": existing_tool(npm + ("--version",), desktop, env),
            "cargo": existing_tool(RUST + ("--version",), desktop, env),
        },
        "steps": {},
    }
    for tool, version in (("node", "v22.19.0"), ("pnpm", "11.7.0")):
        if report["tools"][tool] != version:
            report["tools"][tool] = None
    static_steps(ctx, args, report)
    package_steps(ctx, args, report)
    check_checkout(root, args.commit)
    report["windowsAdmission"] = admission(report)
    report["portableChecksComplete"] = all(report["steps"][name]["status"] in {"passed", "reused"} for name in STATIC_STEPS)
    portable.write_bytes(out / "report.json", portable.json_bytes(report))
    selected_portable = set(args.only or STATIC_STEPS).intersection(STATIC_STEPS)
    failed = any(record["status"] == "failed" for record in report["steps"].values()) or any(
        report["steps"][name]["status"] == "skipped" for name in selected_portable
    )
    return report, 1 if failed or args.require_windows and not report["windowsAdmission"]["eligible"] else 0
