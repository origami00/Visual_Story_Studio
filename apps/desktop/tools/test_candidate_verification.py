"""Synthetic evidence and portable exercises. Windows-only operations are skipped elsewhere."""

from pathlib import Path
import os
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4

from candidate_evidence import (
    EXTENDED_RUNS, LEGACY_REOPEN, MANUAL_CHECKS, REQUIRED_EXTENSIONS, REQUIRED_UPGRADE,
    RETRY_UPGRADE, RUNS, identity, manual_template, runtime_proof, validate,
)
from candidate_exercise import EXERCISE_FORMAT, STEPS, create_project, exercise, portable, project_fingerprint, release
from candidate_local import STATIC_STEPS, WINDOWS_STEPS, admission, candidate_cache, offline_env, reuse_step, tracked_test_config
from test_windows_portable import ROWS, archive_for

OBSERVED = "2026-12-13T08:00:00.000Z"
LEGACY_SHA = "9" * 64
PREVIOUS_COMMIT = "a" * 40
CANDIDATE_COMMIT = "b" * 40
CANDIDATE_ROWS = ROWS + [[5, "d09_assets", "4" * 64]]


class CandidateVerificationTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.previous_zip = self.folder / "previous.zip"
        self.candidate_zip = self.folder / "candidate.zip"
        self.previous_sha = archive_for(self.previous_zip, rows=CANDIDATE_ROWS, commit=PREVIOUS_COMMIT)
        self.candidate_sha = archive_for(self.candidate_zip, rows=CANDIDATE_ROWS, commit=CANDIDATE_COMMIT)
        self.previous = release(self.previous_zip, self.previous_sha, PREVIOUS_COMMIT)
        self.candidate = release(self.candidate_zip, self.candidate_sha, CANDIDATE_COMMIT)
        self.exercise_path = self.folder / "exercise.json"
        self.runtime_path = self.folder / "runtime"
        self.runtime_path.mkdir()
        self.manual_path = self.folder / "manual.json"

    def save(self, path, item):
        path.write_bytes(portable.json_bytes(item))

    def make_reports(self):
        self.exercise_report = {
            "format": EXERCISE_FORMAT, "platform": portable.TARGET, "filesystem": "NTFS",
            "checks": list(STEPS), "previous": self.previous, "candidate": self.candidate,
            "syntheticProjectBefore": "a" * 64, "syntheticProjectAfter": "a" * 64, "shareViolation": 32,
        }
        self.save(self.exercise_path, self.exercise_report)
        self.runtime = {}
        for mode, (count, assertions) in RUNS.items():
            exercise_id = str(uuid4())
            directory = self.runtime_path / ("vss-writing-" + exercise_id)
            directory.mkdir()
            launches, exits, crashes = [], [], []
            for index in range(count):
                pid = 1051 + index
                sha = LEGACY_SHA if mode == "upgrade-work" and index in {0, count - 1} else self.candidate["exeSha256"]
                launch = {"exe": r"C:\vss\vss-desktop-dev.exe", "pid": pid, "sha256": sha,
                          "webview": {"agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"}}
                launches.append(launch)
                code = 1 if mode == "history-recovery" and index < 3 else 0
                exit_record = {"pid": pid, "code": code, "signal": None, "at": OBSERVED}
                exits.append(exit_record)
                if code:
                    crashes.append({**exit_record, "launch": index + 1})
            labels = REQUIRED_UPGRADE if mode == "upgrade-work" else {f"Synthetic assertion {i}" for i in range(assertions)}
            assertion_pid = {RETRY_UPGRADE: 1052, LEGACY_REOPEN: 1054}
            report = {"mode": mode, "exercise": exercise_id, "exeSha256": self.candidate["exeSha256"],
                      "receipts": [{"pid": assertion_pid.get(label, 1051), "label": label, "at": OBSERVED}
                                   for label in sorted(labels)],
                      "errors": [], "crashes": crashes, "exits": exits, "launches": launches, "complete": True}
            if mode == "upgrade-work":
                report["legacySha256"] = LEGACY_SHA
                reopened = {
                    "databaseSha256": "a" * 64, "bindingSha256": "b" * 64, "descriptorSha256": "c" * 64,
                    "backupSha256": "d" * 64, "manifestSha256": "e" * 64,
                }
                report["upgrade"] = {
                    "legacy": LEGACY_SHA, "before": {"versions": ROWS}, "upgraded": {"versions": CANDIDATE_ROWS},
                    "final": {"versions": CANDIDATE_ROWS}, "source": "0" * 64, "registration": "b" * 64,
                    "preMigration": "d" * 64, "preMigrationManifest": "e" * 64,
                    "rejectedConfirmation": {"databaseSha256": "0" * 64, "bindingSha256": "b" * 64,
                                             "journalBeforeSha256": "1" * 64, "journalAfterSha256": "1" * 64},
                    "legacyReopen": {"newerSchema": 5, "copiedSchema": 4, "copiedSha256": "d" * 64,
                                     "originalRejection": "DATABASE_SCHEMA_NEWER_THAN_APP",
                                     "copyRejection": "BINDING_MISMATCH",
                                     "before": reopened, "after": reopened.copy()},
                }
            if mode == "webview":
                launches[0].update(
                    transport="webview2-controller", debugPort=0, userDataRoot="exercise-profile",
                    bindingsEmpty=True, webviewPid=9051, hwnd="20491",
                    webview={"agent": "Edg/140.0", "width": 1000, "height": 750, "scale": 1.25},
                )
                report.update(projectCenter=True, nativeClose=True,
                              ipc={"listProjects": 0, "registeredProjects": 0, "invalidRegistrations": 0})
            if mode == "history-performance":
                report["historyPerformance"] = {
                    "status": "validation", "evidencePreserved": True, "observedNormalExits": 2, "processExits": exits,
                }
            report_path = directory / "results.json"
            self.save(report_path, report)
            self.runtime[mode] = report_path, report
        self.manual = manual_template(self.candidate)
        for key, record in zip(MANUAL_CHECKS, self.manual["checks"]):
            name = key + ".txt"
            data = ("synthetic QA fixture " + key).encode("utf-8")
            (self.folder / name).write_bytes(data)
            record.update(status="passed", reviewer="Synthetic reviewer", observedAt=OBSERVED,
                          artifact={"file": name, "sha256": portable.full_hash(data)})
        self.save(self.manual_path, self.manual)

    def valid(self):
        with patch("candidate_evidence.verify_oracle", side_effect=lambda mode, _: portable.full_hash(mode.encode())):
            return validate(self.previous, self.candidate, self.exercise_path, self.runtime_path,
                            self.manual_path, LEGACY_SHA)

    def test_exact_candidate_and_all_proofs_are_required(self):
        self.make_reports()
        summary = self.valid()
        self.assertEqual(summary["candidate"], identity(self.candidate))
        self.assertEqual(summary["previous"], identity(self.previous))
        self.assertIs(summary["evidenceComplete"], True)
        self.assertEqual(set(summary["runtimeReports"]), set(RUNS))
        path, report = self.runtime["core"]
        receipt = report["receipts"].pop()
        self.save(path, report)
        with self.assertRaisesRegex(portable.PackageError, "assertions are incomplete"):
            self.valid()
        report["receipts"].append(receipt)
        self.save(path, report)
        with self.assertRaisesRegex(portable.PackageError, "commit"):
            release(self.candidate_zip, self.candidate_sha, PREVIOUS_COMMIT)
        with self.assertRaisesRegex(portable.PackageError, "Archive SHA"):
            release(self.candidate_zip, self.previous_sha, CANDIDATE_COMMIT)
        self.runtime["chapters"][0].unlink()
        with self.assertRaises(FileNotFoundError):
            self.valid()

    def test_checks_actual_launch_identity_in_addition_to_summary(self):
        self.make_reports()
        path, result = self.runtime["upgrade-work"]
        result["legacySha256"] = self.candidate["exeSha256"]
        self.save(path, result)
        with self.assertRaisesRegex(portable.PackageError, "legacy executable"):
            self.valid()
        result["legacySha256"] = LEGACY_SHA
        result["launches"][1]["sha256"] = self.previous["exeSha256"]
        self.save(path, result)
        with self.assertRaisesRegex(portable.PackageError, "different executable"):
            self.valid()
        result["launches"][1]["sha256"] = self.candidate["exeSha256"]
        result["launches"][3]["sha256"] = self.candidate["exeSha256"]
        self.save(path, result)
        with self.assertRaisesRegex(portable.PackageError, "different executable"):
            self.valid()
        result["launches"][3]["sha256"] = LEGACY_SHA
        result["receipts"].pop()
        self.save(path, result)
        with self.assertRaisesRegex(portable.PackageError, "omitted preservation"):
            self.valid()

    def test_upgrade_evidence_rejects_changed_recovery_source_or_retained_pair(self):
        self.make_reports()
        path, report = self.runtime["upgrade-work"]
        retry = report["upgrade"]["rejectedConfirmation"]
        retry["journalAfterSha256"] = "2" * 64
        self.save(path, report)
        with self.assertRaisesRegex(portable.PackageError, "preserve its source"):
            self.valid()
        retry["journalAfterSha256"] = retry["journalBeforeSha256"]
        legacy = report["upgrade"]["legacyReopen"]
        legacy["after"]["manifestSha256"] = "0" * 64
        self.save(path, report)
        with self.assertRaisesRegex(portable.PackageError, "did not preserve"):
            self.valid()
        legacy["after"] = legacy["before"].copy()
        report["upgrade"]["final"]["versions"] = ROWS
        self.save(path, report)
        with self.assertRaisesRegex(portable.PackageError, "packaged migration lineage"):
            self.valid()

    def test_extension_reports_do_not_replace_or_break_release_evidence(self):
        self.make_reports()
        for mode, (count, _) in EXTENDED_RUNS.items():
            key = str(uuid4())
            folder = self.runtime_path / ("vss-writing-" + key)
            folder.mkdir()
            releases = [
                {"exe": r"C:\vss\vss-desktop-dev.exe", "pid": index + 901,
                 "sha256": self.candidate["exeSha256"],
                 "webview": {"agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"}}
                for index in range(count)
            ]
            trace = {
                "mode": mode, "exercise": key, "exeSha256": self.candidate["exeSha256"],
                "receipts": [{"pid": 901, "label": label, "at": OBSERVED} for label in REQUIRED_EXTENSIONS[mode]],
                "complete": True, "errors": [], "crashes": [], "launches": releases,
                "exits": [{"pid": launch["pid"], "code": 0, "signal": None, "at": OBSERVED} for launch in releases],
            }
            self.save(folder / "results.json", trace)
        self.assertEqual(set(self.valid()["runtimeReports"]), set(RUNS))
        extension, independent = runtime_proof(self.runtime_path, self.candidate, None, group="extensions")
        self.assertEqual(set(extension), set(EXTENDED_RUNS))
        self.assertEqual(independent, {})
        (folder / "results.json").unlink()
        folder.rmdir()
        with self.assertRaisesRegex(portable.PackageError, r"Missing Windows runtime evidence \(extensions\)"):
            runtime_proof(self.runtime_path, self.candidate, None, group="extensions")
        self.assertEqual(set(self.valid()["runtimeReports"]), set(RUNS))

    def test_windows_admission_requires_both_groups_and_a_windows_host(self):
        report = {"host": {"windowsX64": True}, "steps": {
            name: {"status": "passed"} for name in STATIC_STEPS + WINDOWS_STEPS
        }}
        self.assertTrue(admission(report)["eligible"])
        report["steps"]["windows-extensions"]["status"] = "skipped"
        status = admission(report)
        self.assertTrue(status["releaseEvidenceComplete"])
        self.assertFalse(status["extensionEvidenceComplete"])
        self.assertFalse(status["eligible"])
        report["steps"]["windows-extensions"]["status"] = "passed"
        report["steps"]["packaged-runtime"]["status"] = "reused"
        self.assertFalse(admission(report)["eligible"])
        report["steps"]["packaged-runtime"]["status"] = "passed"
        report["host"]["windowsX64"] = False
        self.assertIn("Windows x64 host required", admission(report)["blockers"])

    def test_local_candidate_ignores_external_studio_transport(self):
        with patch.dict(os.environ, {"VSS_SERVICE_RUNNER": "stale-probe", "Vss_Service_Runner": "other-probe"}):
            clean = offline_env(self.folder)
            self.assertNotIn("VSS_SERVICE_RUNNER", {key.upper() for key in clean})
            self.assertEqual(clean["CARGO_TARGET_DIR"], str(self.folder))

    def test_candidate_cargo_artifacts_are_scoped_by_worktree_and_full_source(self):
        cache = self.folder / "cache"
        cache.mkdir()
        one = self.folder / "a"
        two = self.folder / "b"
        one.mkdir()
        two.mkdir()
        first = candidate_cache(cache, one, CANDIDATE_COMMIT)
        self.assertEqual(first.parent, cache)
        first.mkdir()
        previous = first / "existing"
        previous.write_bytes(b"unchanged")
        self.assertEqual(first, candidate_cache(cache, one, CANDIDATE_COMMIT))
        self.assertNotEqual(first, candidate_cache(cache, two, CANDIDATE_COMMIT))
        self.assertNotEqual(first, candidate_cache(cache, one, "b" * 39 + "c"))
        self.assertEqual(previous.read_bytes(), b"unchanged")
        with self.assertRaises(portable.PackageError):
            candidate_cache(cache, one, "c0ffee")
        occupied = candidate_cache(cache, two, PREVIOUS_COMMIT)
        occupied.write_bytes(b"not a directory")
        with self.assertRaises(portable.PackageError):
            candidate_cache(cache, two, PREVIOUS_COMMIT)

    def test_offline_build_dir_cannot_be_redirected_to_another_checkout(self):
        with patch.dict(os.environ, {"CARGO_BUILD_TARGET_DIR": "old", "Cargo_Target_Dir": "other",
                                    "CARGO_BUILD_BUILD_DIR": "stale"}):
            env = offline_env(self.folder)
        self.assertEqual(env["CARGO_TARGET_DIR"], str(self.folder))
        self.assertEqual(env["CARGO_BUILD_BUILD_DIR"], str(self.folder))
        self.assertNotIn("CARGO_BUILD_TARGET_DIR", env)
        self.assertNotIn("Cargo_Target_Dir", env)

    def test_local_step_reuses_only_matching_log_and_inputs(self):
        prior = self.folder / "local-prior"
        destination = self.folder / "local-fresh"
        prior.mkdir()
        destination.mkdir()
        content = b"synthetic check output\n"
        (prior / "web-tests.log").write_bytes(content)
        fingerprint = "a" * 64
        previous = {"steps": {"web-tests": {"status": "passed", "inputSha256": fingerprint,
                    "logSha256": portable.full_hash(content)}}}
        self.assertIsNone(reuse_step({"out": destination}, "web-tests", "b" * 64, previous, prior))
        result = reuse_step({"out": destination}, "web-tests", fingerprint, previous, prior)
        self.assertEqual(result["status"], "reused")
        copy = destination / "web-tests.log"
        self.assertEqual(copy.read_bytes(), content)
        copy.unlink()
        (prior / "web-tests.log").write_bytes(b"changed log")
        self.assertIsNone(reuse_step({"out": destination}, "web-tests", fingerprint, previous, prior))
        self.assertFalse(copy.exists())

    def test_local_vitest_config_only_scans_tracked_source_fixtures(self):
        desktop = self.folder / "test-allowlist"
        desktop.mkdir()
        subprocess.run(["git", "init", "--quiet"], cwd=desktop, check=True)
        for name in ("src/writer.test.ts", "tests/adapter.test.ts", "src-tauri/target/src/scratch.test.ts",
                     "src/untracked.test.ts"):
            path = desktop / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("synthetic test", encoding="utf-8")
        subprocess.run(["git", "add", "--", "src/writer.test.ts", "tests/adapter.test.ts",
                        "src-tauri/target/src/scratch.test.ts"], cwd=desktop, check=True)
        config = tracked_test_config({"desktop": desktop, "out": self.folder})
        data = portable.strict_json(config.read_bytes().removeprefix(b"export default "))
        self.assertEqual(data["test"]["include"], ["src/writer.test.ts", "tests/adapter.test.ts"])

    def test_manual_record_cannot_skip_a_review_or_reference_another_binary(self):
        self.make_reports()
        self.manual["checks"][0]["status"] = "skipped"
        self.save(self.manual_path, self.manual)
        with self.assertRaisesRegex(portable.PackageError, "skipped"):
            self.valid()
        self.manual["checks"][0]["status"] = "passed"
        self.manual["candidate"]["exeSha256"] = self.previous["exeSha256"]
        self.save(self.manual_path, self.manual)
        with self.assertRaisesRegex(portable.PackageError, "Manual review does not match"):
            self.valid()
        self.manual["candidate"]["exeSha256"] = self.candidate["exeSha256"]
        (self.folder / self.manual["checks"][0]["artifact"]["file"]).write_bytes(b"changed")
        self.save(self.manual_path, self.manual)
        with self.assertRaisesRegex(portable.PackageError, "artifact bytes differ"):
            self.valid()

    def test_missing_rollback_or_drift_cannot_report_evidence_complete(self):
        self.make_reports()
        self.exercise_report["checks"].remove("rollback-to-verified-previous-copy")
        self.save(self.exercise_path, self.exercise_report)
        with self.assertRaisesRegex(portable.PackageError, "rollback exercise is incomplete"):
            self.valid()
        self.exercise_report["checks"] = list(STEPS)
        self.exercise_report["syntheticProjectAfter"] = "b" * 64
        self.save(self.exercise_path, self.exercise_report)
        with self.assertRaisesRegex(portable.PackageError, "retention is unverified"):
            self.valid()

    def test_machine_evidence_rejects_missing_backup_and_export_artifacts(self):
        self.make_reports()
        with self.assertRaisesRegex(portable.PackageError, "Independent backup evidence"):
            validate(self.previous, self.candidate, self.exercise_path, self.runtime_path,
                     self.manual_path, LEGACY_SHA)

    def test_cli_cannot_emit_a_pass_for_template_or_wrong_release(self):
        tool = Path(__file__).with_name("windows-candidate-verification.py")
        command = [sys.executable, "-B", str(tool), "manual-template", "--candidate-zip", str(self.candidate_zip),
                   "--candidate-sha256", self.candidate_sha, "--candidate-commit", CANDIDATE_COMMIT]
        process = subprocess.run(command, capture_output=True, check=True)
        template = portable.strict_json(process.stdout)
        self.assertTrue(all(item["status"] == "pending" for item in template["checks"]))
        self.assertNotIn("evidenceComplete", template)
        wrong = subprocess.run([*command[:-1], PREVIOUS_COMMIT], capture_output=True)
        self.assertNotEqual(wrong.returncode, 0)
        self.assertEqual(wrong.stdout, b"")

    def test_synthetic_project_fingerprint_reads_sqlite_and_covers_assets(self):
        project = self.folder / "synthetic"
        create_project(project)
        first = project_fingerprint(project)
        (project / "assets" / "synthetic.txt").write_bytes(b"changed")
        self.assertNotEqual(first, project_fingerprint(project))

    def test_pointer_lock_acquisition_failure_is_not_accepted_as_failed_activation(self):
        error = PermissionError("synthetic failure to acquire the pointer handle")
        error.winerror = 32
        with patch("candidate_exercise.require_windows"), patch("candidate_exercise.hold_pointer", side_effect=error):
            with self.assertRaisesRegex(PermissionError, "acquire the pointer"):
                exercise(self.previous_zip, self.previous, self.candidate_zip, self.candidate)

    @unittest.skipUnless(os.name == "nt", "The real Windows file-sharing exercise needs Windows x64 NTFS.")
    def test_native_file_sharing_blocks_failed_switch_and_preserves_project(self):
        result = exercise(self.previous_zip, self.previous, self.candidate_zip, self.candidate)
        self.assertEqual(result["checks"], list(STEPS))
        self.assertIn(result["shareViolation"], {5, 32})
        self.assertEqual(result["syntheticProjectBefore"], result["syntheticProjectAfter"])

    @unittest.skipIf(os.name == "nt", "This case verifies that non-Windows cannot attest the Windows exercise.")
    def test_non_windows_cannot_run_the_native_exercise(self):
        with self.assertRaisesRegex(portable.PackageError, "Windows x64"):
            exercise(self.previous_zip, self.previous, self.candidate_zip, self.candidate)


if __name__ == "__main__":
    unittest.main()
