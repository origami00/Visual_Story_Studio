"""Read and bind Windows acceptance evidence to one packaged executable."""

from datetime import datetime
from pathlib import Path, PurePosixPath, PureWindowsPath
import re
import subprocess
import sys

from candidate_exercise import EXERCISE_FORMAT, STEPS, portable, release_pair

MANUAL_FORMAT = "vss.desktop.development.manual-acceptance.v1"
SUMMARY_FORMAT = "vss.desktop.development.candidate-evidence.v1"
MANUAL_CHECKS = {
    "project-and-reopen": "创建合成 IP 项目并安全关闭重开",
    "world-facts": "写入并重开基础世界观事实",
    "story-structure": "建立、调整和重开故事骨架",
    "novel-and-screenplay": "分别编辑并重开小说和剧本",
    "document-versions": "建立、比较及恢复独立正文版本",
}
RUNS = {
    # Native launches and minimum distinct successful assertions in writing-smoke.
    "core": (3, 8), "editing": (3, 4), "chapters": (3, 5), "chapter-failure": (2, 4),
    "chapter-layout": (2, 5), "history-structure": (2, 4), "history-recovery": (7, 5),
    "backup": (3, 6), "export": (2, 14), "export-scale": (2, 14), "export-pdf": (1, 2),
    "upgrade-work": (4, 5), "webview": (1, 2), "history-performance": (2, 5),
}
EXTENDED_RUNS = {
    "workspace-windows": (3, 3), "cli-inspect": (2, 1), "cli-batch-edit": (2, 1),
    "cli-chapter-structure": (2, 1),
}
REQUIRED_EXTENSIONS = {
    "workspace-windows": {
        "A separate native WebView receives saved text while IPC and browser storage isolate the editor",
        "Independent targets remain stable and cross-window navigation flushes pending text",
        "Restart restores remembered and named task layouts, an empty task closes their exact window set, and main exit closes all windows",
    },
    "cli-inspect": {
        "Separate CLI process honored project lock, cancel and scoped native consent; metadata read preserved project bytes",
    },
    "cli-batch-edit": {
        "Native CLI cancelled and atomically edited two reopened prose documents of one Work, recovered sealed receipts, and rejected a stale plan",
    },
    "cli-chapter-structure": {
        "The native CLI previewed, cancelled and committed exact chapter operations; reopen preserved text and archived identities",
    },
}
RUN_GROUPS = {"release": RUNS, "extensions": EXTENDED_RUNS}
ALL_RUNS = {**RUNS, **EXTENDED_RUNS}
RETRY_UPGRADE = "Unresolved recovery evidence blocks confirmation and a fresh approval retries from intact 004"
LEGACY_REOPEN = "The pinned 004 executable rejects the upgraded project and its unregistered offline copy, preserving both"
REQUIRED_UPGRADE = {
    "Candidate E created, saved and closed a bound 004 fixture with a named version",
    "Cancel leaves database and backups untouched. Explicit migration preserves registration, content, history, receipts and verified source backup",
    "Search by description, rename, archive last work, reopen and restore preserve every content block, version and command identity",
    RETRY_UPGRADE,
    LEGACY_REOPEN,
}
RUN_NAME = re.compile(r"vss-writing-([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12})\Z")
MAX_REPORT = 4 * 1024 * 1024
MAX_ARTIFACT = 32 * 1024 * 1024


def read_proof(path):
    path = Path(path)
    parent = portable.directory_path(path.parent)
    raw = portable.read_regular(parent / path.name, MAX_REPORT)
    parsed = portable.strict_json(raw)
    portable.require(isinstance(parsed, dict), f"Expected an evidence object: {path.name}")
    return parsed, portable.full_hash(raw)


def identity(release_info):
    return {key: release_info[key] for key in ("sourceCommit", "archiveSha256", "exeSha256")}


def exercise_proof(path, previous, candidate):
    result, digest = read_proof(path)
    expected = {"format", "platform", "filesystem", "previous", "candidate", "checks",
                "shareViolation", "syntheticProjectBefore", "syntheticProjectAfter"}
    portable.require(set(result) == expected and result["format"] == EXERCISE_FORMAT
                     and result["platform"] == portable.TARGET and result["filesystem"] == "NTFS",
                     "Expected the Windows x64 NTFS portable exercise record.")
    portable.require(result["candidate"] == candidate and result["previous"] == previous,
                     "Portable exercise package identities differ.")
    portable.require(result["checks"] == list(STEPS) and type(result["shareViolation"]) is int
                     and result["shareViolation"] in {5, 32}, "The Windows rollback exercise is incomplete.")
    portable.require(portable.is_hex(result["syntheticProjectBefore"])
                     and result["syntheticProjectAfter"] == result["syntheticProjectBefore"],
                     "Synthetic project retention is unverified.")
    return digest


def utc_timestamp(value):
    if not isinstance(value, str) or not value.endswith("Z"):
        return False
    try:
        datetime.fromisoformat(value[:-1] + "+00:00")
    except ValueError:
        return False
    return "T" in value


def text(value, maximum):
    return isinstance(value, str) and bool(value.strip()) and len(value) <= maximum and not any(
        ord(character) < 32 for character in value
    )


def artifact(root, reference):
    portable.require(isinstance(reference, dict) and set(reference) == {"file", "sha256"},
                     "Manual evidence needs a local artifact and SHA-256.")
    file = reference["file"]
    portable.require(text(file, 240) and portable.is_hex(reference["sha256"])
                     and not any(char in file for char in "\\:"),
                     "Manual evidence must use a relative file and a full SHA-256.")
    relative = PurePosixPath(file)
    portable.require(not relative.is_absolute() and all(part not in {"", ".", ".."} for part in file.split("/"))
                     and relative.suffix.lower() in {".png", ".jpg", ".jpeg", ".txt", ".md", ".mp4"},
                     "Manual artifact needs a safe, relative evidence filename.")
    directory = portable.directory_path(root.joinpath(*relative.parts[:-1]))
    content = portable.read_regular(directory / relative.name, MAX_ARTIFACT)
    portable.require(bool(content) and portable.full_hash(content) == reference["sha256"],
                     f"Manual artifact bytes differ: {relative.name}.")


def manual_proof(path, candidate):
    result, digest = read_proof(path)
    portable.require(set(result) == {"format", "candidate", "checks"}
                     and result["format"] == MANUAL_FORMAT and result["candidate"] == identity(candidate),
                     "Manual review does not match this exact packaged executable.")
    items = result["checks"]
    portable.require(isinstance(items, list) and len(items) == len(MANUAL_CHECKS),
                     "Every manual item must have a recorded result.")
    remaining = set(MANUAL_CHECKS)
    directory = portable.directory_path(Path(path).parent)
    for item in items:
        portable.require(isinstance(item, dict) and set(item) == {"id", "status", "reviewer", "observedAt", "artifact"},
                         "Invalid manual result.")
        key = item["id"]
        portable.require(isinstance(key, str) and key in remaining,
                         "Unknown or duplicate manual verification item.")
        portable.require(item["status"] == "passed" and text(item["reviewer"], 120)
                         and utc_timestamp(item["observedAt"]),
                         f"Manual verification is missing, skipped, or not passed: {key}.")
        artifact(directory, item["artifact"])
        remaining.remove(key)
    return digest


def manual_template(candidate):
    return {
        "format": MANUAL_FORMAT, "candidate": identity(candidate),
        "checks": [{"id": key, "status": "pending", "reviewer": "", "observedAt": "",
                    "artifact": {"file": "", "sha256": ""}}
                   for key in MANUAL_CHECKS],
    }


def verified_launches(report, mode, candidate_sha, legacy_sha):
    launches = report.get("launches")
    exits = report.get("exits")
    crashes = report.get("crashes")
    count, _ = ALL_RUNS[mode]
    portable.require(isinstance(launches, list) and isinstance(exits, list)
                     and len(launches) == len(exits) == count and isinstance(crashes, list)
                     and len(crashes) == (3 if mode == "history-recovery" else 0),
                     f"Missing or incomplete launch and exit records: {mode}.")
    by_launch = {}
    for crash in crashes:
        portable.require(isinstance(crash, dict) and type(crash.get("launch")) is int
                         and 1 <= crash["launch"] <= count and crash["launch"] not in by_launch,
                         f"Invalid exercise crash evidence: {mode}.")
        by_launch[crash["launch"]] = crash
    pids = set()
    for index, (launch, exit_record) in enumerate(zip(launches, exits)):
        portable.require(isinstance(launch, dict) and isinstance(exit_record, dict)
                         and type(launch.get("pid")) is int and launch["pid"] > 0 and launch["pid"] == exit_record.get("pid"),
                         f"Launch and exit process identities differ: {mode}.")
        expected_sha = legacy_sha if mode == "upgrade-work" and index in {0, count - 1} else candidate_sha
        path = launch.get("exe")
        portable.require(launch.get("sha256") == expected_sha and text(path, 2048)
                         and PureWindowsPath(path).is_absolute() and PureWindowsPath(path).name.lower() == portable.EXE,
                         f"A native process used a different executable: {mode}.")
        view = launch.get("webview")
        portable.require(isinstance(view, dict) and text(view.get("agent"), 1024),
                         f"Missing native Windows WebView evidence: {mode}.")
        if mode == "webview":
            portable.require(
                re.fullmatch(r"(?:Edg|Chrome)/[0-9.]+", view["agent"]) is not None
                and launch.get("transport") == "webview2-controller"
                and type(launch.get("debugPort")) is int and launch["debugPort"] == 0
                and launch.get("userDataRoot") == "exercise-profile" and launch.get("bindingsEmpty") is True
                and type(launch.get("webviewPid")) is int and launch["webviewPid"] > 0
                and launch["webviewPid"] != launch["pid"]
                and all(type(view.get(key)) in {int, float} and 0 < view[key] for key in ("width", "height", "scale"))
                and isinstance(launch.get("hwnd"), str) and launch["hwnd"].isdigit() and int(launch["hwnd"]) > 0,
                "The packaged WebView2 controller and its isolated native window were not verified.")
        else:
            portable.require("Windows NT" in view["agent"], f"Missing native Windows WebView evidence: {mode}.")
        portable.require(utc_timestamp(exit_record.get("at")), f"Invalid exit time: {mode}.")
        crash = by_launch.get(index + 1)
        if crash is None:
            portable.require(type(exit_record.get("code")) is int and exit_record["code"] == 0
                             and exit_record.get("signal") is None, f"Unverified native exit: {mode}.")
        else:
            exit_code = exit_record.get("code")
            ended = (type(exit_code) is int and exit_code != 0) or exit_record.get("signal") == "SIGKILL"
            portable.require(ended and all(crash.get(key) == exit_record.get(key) for key in ("pid", "code", "signal")),
                             "A planned recovery crash lacks matching process evidence.")
        pids.add(launch["pid"])
    return pids


def verify_upgrade(report, candidate, legacy_sha):
    upgrade = report.get("upgrade")
    portable.require(isinstance(upgrade, dict) and upgrade.get("legacy") == legacy_sha,
                     "The upgrade trace is missing or names a different legacy executable.")
    for stage, lineage in (("before", candidate["lineage"][:4]),
                           ("upgraded", candidate["lineage"]), ("final", candidate["lineage"])):
        observed = upgrade.get(stage)
        portable.require(isinstance(observed, dict) and observed.get("versions") == lineage,
                         f"The upgrade trace does not match the packaged migration lineage: {stage}.")
    retry = upgrade.get("rejectedConfirmation")
    portable.require(isinstance(retry, dict) and portable.is_hex(upgrade.get("source"))
                     and portable.is_hex(upgrade.get("registration"))
                     and retry.get("databaseSha256") == upgrade["source"]
                     and retry.get("bindingSha256") == upgrade["registration"]
                     and portable.is_hex(retry.get("journalBeforeSha256"))
                     and retry.get("journalAfterSha256") == retry["journalBeforeSha256"],
                     "The failed upgrade confirmation did not preserve its source, binding and recovery evidence.")
    legacy = upgrade.get("legacyReopen")
    portable.require(isinstance(legacy, dict) and type(legacy.get("newerSchema")) is int
                     and legacy["newerSchema"] == candidate["schema"] and candidate["schema"] > 4
                     and legacy.get("copiedSchema") == 4
                     and legacy.get("originalRejection") == "DATABASE_SCHEMA_NEWER_THAN_APP"
                     and legacy.get("copyRejection") == "BINDING_MISMATCH",
                     "The 004 executable did not demonstrate both upgrade and binding refusal.")
    before = legacy.get("before")
    keys = {"databaseSha256", "bindingSha256", "descriptorSha256", "backupSha256", "manifestSha256"}
    portable.require(isinstance(before, dict) and set(before) == keys
                     and all(portable.is_hex(before[key]) for key in keys)
                     and legacy.get("after") == before
                     and before["bindingSha256"] == upgrade["registration"]
                     and before["databaseSha256"] != upgrade["source"]
                     and before["backupSha256"] == upgrade.get("preMigration") == legacy.get("copiedSha256")
                     and before["manifestSha256"] == upgrade.get("preMigrationManifest"),
                     "Legacy reopen did not preserve the upgraded database, binding, descriptor and backup pair.")


def runtime_record(folder, exercise_id, candidate, legacy_sha, selected):
    result, digest = read_proof(folder / "results.json")
    mode = result.get("mode")
    portable.require(isinstance(mode, str) and mode in ALL_RUNS, "Unknown Windows runtime evidence mode.")
    if mode not in selected:
        return None
    portable.require(result.get("exercise") == exercise_id
                     and result.get("complete") is True and result.get("errors") == []
                     and "failure" not in result, "A Windows runtime record is missing or incomplete.")
    candidate_sha = candidate["exeSha256"]
    portable.require(result.get("exeSha256") == candidate_sha, f"Runtime binary differs: {mode}.")
    if mode == "upgrade-work":
        portable.require(result.get("legacySha256") == legacy_sha,
                         "Upgrade exercised a different legacy executable.")
    pids = verified_launches(result, mode, candidate_sha, legacy_sha)
    receipts = result.get("receipts")
    portable.require(isinstance(receipts, list) and bool(receipts), f"Missing runtime assertions: {mode}.")
    labels = set()
    for entry in receipts:
        portable.require(isinstance(entry, dict) and type(entry.get("pid")) is int and entry["pid"] in pids
                         and text(entry.get("label"), 1200) and utc_timestamp(entry.get("at")),
                         f"Invalid runtime assertion record: {mode}.")
        labels.add(entry["label"])
    if mode == "upgrade-work":
        portable.require(REQUIRED_UPGRADE <= labels, "Upgrade evidence omitted preservation, cancellation, recovery or legacy checks.")
        for label, index in ((RETRY_UPGRADE, 1), (LEGACY_REOPEN, 3)):
            portable.require(any(entry["label"] == label and entry["pid"] == result["launches"][index]["pid"]
                                 for entry in receipts), "An upgrade assertion named a different process.")
        verify_upgrade(result, candidate, legacy_sha)
    if mode == "webview":
        portable.require(result.get("projectCenter") is True and result.get("nativeClose") is True
                         and result.get("ipc") == {"listProjects": 0, "registeredProjects": 0, "invalidRegistrations": 0},
                         "The packaged WebView2 launch omitted its native project center or verified close.")
    if mode == "history-performance":
        history = result.get("historyPerformance")
        portable.require(isinstance(history, dict) and history.get("status") == "validation"
                         and history.get("evidencePreserved") is True and history.get("observedNormalExits") == 2
                         and history.get("processExits") == result["exits"],
                         "The packaged history performance run omitted its real process or integrity evidence.")
    if mode in REQUIRED_EXTENSIONS:
        portable.require(REQUIRED_EXTENSIONS[mode] <= labels,
                         f"The extension is missing its native behavior assertions: {mode}.")
    _, required_assertions = ALL_RUNS[mode]
    portable.require(len(labels) >= required_assertions, f"Runtime assertions are incomplete: {mode}.")
    return mode, digest


def verify_oracle(mode, run_directory):
    tools = Path(__file__).resolve().parent.parent / "tests"
    script = tools / f"verify-{mode}.py"
    argument = run_directory if mode == "backup" else run_directory / "export-manifest.json"
    try:
        result = subprocess.run([sys.executable, "-X", "utf8", "-I", "-B", str(script), str(argument)],
                                capture_output=True, check=True)
    except subprocess.CalledProcessError as error:
        raise portable.PackageError(f"Independent {mode} evidence validation failed.") from error
    data = portable.strict_json(result.stdout)
    portable.require(isinstance(data, dict) and bool(data), f"Missing independent {mode} evidence.")
    return portable.full_hash(result.stdout)


def runtime_proof(directory, candidate, legacy_sha, group="release"):
    if group == "release":
        portable.release_key(legacy_sha)
        portable.require(legacy_sha != candidate["exeSha256"], "The legacy and candidate binaries must differ.")
    required = RUN_GROUPS[group]
    root = portable.directory_path(directory)
    reports = {}
    runs = {}
    for item in sorted(root.iterdir()):
        match = RUN_NAME.fullmatch(item.name)
        if match is None:
            continue
        path = portable.directory_path(item)
        accepted = runtime_record(path, match[1], candidate, legacy_sha, required)
        if accepted is None:
            continue
        mode, digest = accepted
        portable.require(mode not in reports, f"Duplicate Windows run: {mode}. Use one reviewed record per mode.")
        reports[mode] = digest
        runs[mode] = path
    missing = required.keys() - reports.keys()
    portable.require(not missing, f"Missing Windows runtime evidence ({group}): {', '.join(sorted(missing))}.")
    independent = {mode: verify_oracle(mode, runs[mode]) for mode in ("backup", "export")} if group == "release" else {}
    return {mode: reports[mode] for mode in required}, independent


def validate(previous, candidate, exercise_path, runtime_dir, manual_path, legacy_sha):
    release_pair(previous, candidate)
    portable.require(candidate["version"].split(".")[:2] == ["0", "1"], "Expected a V0.1 candidate.")
    exercise_sha = exercise_proof(exercise_path, previous, candidate)
    manual_sha = manual_proof(manual_path, candidate)
    runtime, independent = runtime_proof(runtime_dir, candidate, legacy_sha)
    return {
        "format": SUMMARY_FORMAT, "evidenceComplete": True,
        "candidate": identity(candidate), "previous": identity(previous), "legacyExeSha256": legacy_sha,
        "exerciseSha256": exercise_sha, "runtimeReports": runtime, "independentVerification": independent,
        "manualSha256": manual_sha,
    }
