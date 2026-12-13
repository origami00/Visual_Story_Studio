#!/usr/bin/env python3
"""Check Development portable rollback and assemble exact-binary V0.1 evidence."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile
from zipfile import BadZipFile

from candidate_evidence import MANUAL_CHECKS, RUN_GROUPS, manual_template, runtime_proof, validate
from candidate_exercise import check_current, exercise, portable, release, require_windows
from candidate_installer import build_installer, exercise_installers, installer_plan
from candidate_local import add_arguments, local


def package_arguments(parser, name):
    parser.add_argument(f"--{name}-zip", required=True, type=Path)
    parser.add_argument(f"--{name}-sha256", required=True, help="Expected archive SHA-256 from the build record.")
    parser.add_argument(f"--{name}-commit", required=True, help="Expected full source commit from the build record.")


def write_result(path, result):
    data = portable.json_bytes(result)
    if path is None:
        print(data.decode("utf-8"), end="")
    else:
        directory = portable.directory_path(path.parent)
        portable.write_bytes(directory / path.name, data)


def runtime(archive, candidate, legacy_path, legacy_sha, output, group="release"):
    require_windows()
    legacy_contents = None
    if group == "release":
        portable.release_key(legacy_sha)
        portable.require(legacy_sha != candidate["exeSha256"], "The legacy and candidate binaries must differ.")
        portable.require(legacy_path is not None, "Release runtime verification needs the recorded 004 executable.")
        legacy_parent = portable.directory_path(legacy_path.parent)
        portable.require(legacy_path.name.lower() == portable.EXE, "Use the recorded legacy Development executable.")
        legacy_contents = portable.read_regular(legacy_parent / legacy_path.name, portable.MAX_EXE)
        portable.require(portable.full_hash(legacy_contents) == legacy_sha, "The legacy executable SHA-256 differs.")
    parent = portable.portable_root(output.parent)
    output = parent / output.name
    output.mkdir()
    smoke = Path(__file__).resolve().parent.parent / "tests" / "writing-smoke.mjs"
    with tempfile.TemporaryDirectory(prefix="vss-packaged-runtime-") as temporary:
        scratch = portable.portable_root(Path(temporary))
        root = scratch / "program"
        root.mkdir()
        portable.init(root)
        portable.stage(root, archive, candidate["archiveSha256"])
        preflight = portable.preflight(root, candidate["archiveSha256"])
        portable.require(preflight["candidateExeSha256"] == candidate["exeSha256"]
                         and preflight["candidateOpenVersion"] == candidate["schema"],
                         "Preflight differs from the verified candidate.")
        portable.select_release(root, candidate["archiveSha256"],
                                expected_pointer=preflight["expectedPointerSha256"])
        legacy = scratch / "legacy"
        legacy.mkdir()
        legacy_executable = legacy / portable.EXE
        if legacy_contents is not None:
            portable.write_bytes(legacy_executable, legacy_contents)
        for mode in RUN_GROUPS[group]:
            executable = check_current(root, candidate)
            args = ["node", str(smoke), str(executable), str(output), "--" + mode]
            if mode == "upgrade-work":
                args.append(str(legacy_executable))
            subprocess.run(args, cwd=smoke.parent.parent, check=True)
        reports, independent = runtime_proof(output, candidate, legacy_sha, group=group)
    return {"candidateExeSha256": candidate["exeSha256"], "legacyExeSha256": legacy_sha,
            "group": group, "runtimeReports": reports, "independentVerification": independent}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    exercise_cli = sub.add_parser("exercise", help="Run real file operations only, on Windows x64 NTFS.")
    validate_cli = sub.add_parser("verify", help="Require all recorded runtime and owner review evidence.")
    runtime_cli = sub.add_parser("runtime", help="Run native Windows checks against the packaged executable.")
    template = sub.add_parser("manual-template", help="Prepare an incomplete exact-candidate review document.")
    add_arguments(sub.add_parser("local", help="Run layered checks with preinstalled tools and record local evidence."))
    setup_plan = sub.add_parser("setup-plan", help="Verify inputs and plan a Development setup fixture.")
    setup_build = sub.add_parser("setup-build", help="Build an isolated setup fixture with preinstalled MakeNSIS.")
    setup_exercise = sub.add_parser("setup-exercise", help="Exercise disposable Windows install, upgrade and program retirement.")
    for command in (exercise_cli, validate_cli, runtime_cli, template, setup_plan, setup_build, setup_exercise):
        package_arguments(command, "candidate")
        command.add_argument("--out", type=Path, help="Write a new evidence file, or print JSON if omitted.")
    for command in (exercise_cli, validate_cli, setup_exercise):
        package_arguments(command, "previous")
    setup_build.add_argument("--makensis", type=Path, required=True)
    setup_build.add_argument("--makensis-sha256", type=portable.release_key, required=True)
    setup_build.add_argument("--installer-dir", type=Path, required=True, help="New artifact directory.")
    for role in ("previous", "candidate"):
        setup_exercise.add_argument(f"--{role}-installer-dir", type=Path, required=True)
        setup_exercise.add_argument(f"--{role}-installer-sha256", type=portable.release_key, required=True)
    validate_cli.add_argument("--exercise-report", required=True, type=Path)
    validate_cli.add_argument("--runtime-evidence", required=True, type=Path)
    validate_cli.add_argument("--manual-review", required=True, type=Path)
    validate_cli.add_argument("--legacy-exe-sha256", required=True, help="Independently recorded SHA-256 of the 004 legacy EXE.")
    runtime_cli.add_argument("--legacy-exe-sha256", help="Independently recorded SHA-256 required for the release group.")
    runtime_cli.add_argument("--legacy-exe", type=Path)
    runtime_cli.add_argument("--group", choices=RUN_GROUPS, default="release")
    runtime_cli.add_argument("--runtime-evidence", required=True, type=Path, help="New directory for synthetic runtime evidence.")
    args = parser.parse_args()
    try:
        if args.action == "local":
            result, status = local(args)
            write_result(None, result)
            return status
        if args.action.startswith("setup-"):
            candidate_input = (args.candidate_zip, args.candidate_sha256, args.candidate_commit)
            if args.action == "setup-plan":
                result = installer_plan(*candidate_input)
            elif args.action == "setup-build":
                result = build_installer(*candidate_input, args.makensis, args.makensis_sha256, args.installer_dir)
            else:
                previous_input = (args.previous_zip, args.previous_sha256, args.previous_commit,
                                  args.previous_installer_dir, args.previous_installer_sha256)
                result = exercise_installers(previous_input, (
                    *candidate_input, args.candidate_installer_dir, args.candidate_installer_sha256,
                ))
            write_result(args.out, result)
            return 0
        candidate = release(args.candidate_zip, args.candidate_sha256, args.candidate_commit)
        if args.action == "manual-template":
            result = manual_template(candidate)
            if args.out is not None:
                for key, label in MANUAL_CHECKS.items():
                    print(f"{key}  {label}", file=sys.stderr)
        elif args.action == "runtime":
            result = runtime(args.candidate_zip, candidate, args.legacy_exe, args.legacy_exe_sha256,
                             args.runtime_evidence, group=args.group)
        else:
            previous = release(args.previous_zip, args.previous_sha256, args.previous_commit)
            if args.action == "exercise":
                result = exercise(args.previous_zip, previous, args.candidate_zip, candidate)
            else:
                result = validate(previous, candidate, args.exercise_report, args.runtime_evidence,
                                  args.manual_review, args.legacy_exe_sha256)
        write_result(args.out, result)
    except (portable.PackageError, OSError, ValueError, BadZipFile, subprocess.SubprocessError) as error:
        print(f"Candidate evidence incomplete: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
