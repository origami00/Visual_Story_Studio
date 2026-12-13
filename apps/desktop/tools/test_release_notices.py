"""Exercise offline notice selection, artifact identity and publication boundaries."""

import hashlib
import json
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from zipfile import ZipFile

from release_notices import (
    Component, GNU, LOADERS, MSVC, NoticeError, SDK_ID, SDK_VERSION,
    frontend_components, generate, normal_graph, npm_path, render, rust_documents, text, webview_sdk,
)


def digest(data):
    return hashlib.sha256(data).hexdigest()


class GraphTests(unittest.TestCase):
    def test_runtime_graph_skips_dev_build_and_host_proc_macro_dependencies(self):
        identities = ("root", "rust", "build", "dev", "macro", "host-only", "shared")
        kinds = {"macro": ["proc-macro"]}
        packages = [
            {"id": name, "name": "vss-desktop-dev" if name == "root" else name,
             "targets": [{"kind": kinds.get(name, ["lib"])}]} for name in identities
        ]

        def edge(name, kind=None):
            return {"pkg": name, "dep_kinds": [{"kind": kind}]}

        graph = {
            "root": [edge("rust"), edge("dev", "dev"), edge("build", "build"), edge("macro")],
            "rust": [edge("shared")], "macro": [edge("host-only"), edge("shared")],
        }
        metadata = {"packages": packages, "resolve": {"root": "root", "nodes": [
            {"id": name, "deps": graph.get(name, [])} for name in identities
        ]}}
        selected, _ = normal_graph(metadata)
        self.assertEqual({entry["id"] for entry in selected}, {"root", "rust", "shared"})

    def test_notice_output_deduplicates_text_without_erasing_component_attribution(self):
        legal = text(b"Copyright an upstream project; legal contact legal@example.org\r\n")
        a = Component("Runtime", "a", "1.0.0", "MIT", [("LICENSE", legal)])
        b = Component("Runtime", "b", "2.0.0", "MIT", [("LICENSE", legal)])
        data = render([a, b], {"target": MSVC, "sourceCommit": "e" * 40}).decode()
        self.assertIn("Runtime: a 1.0.0", data)
        self.assertIn("Runtime: b 2.0.0", data)
        self.assertEqual(data.count("legal@example.org"), 1)
        self.assertEqual(data.count(digest(legal.encode())), 3)
        self.assertNotIn("cargo_manifest_path", data)

    def test_refuses_private_paths_repository_names_and_credential_text(self):
        for token in (b"/workspace/internal/target", b"C:\\Users\\owner\\package",
                      b"https://github.com/origami00/internal", b"-----BEGIN RSA PRIVATE KEY-----"):
            with self.subTest(token=token), self.assertRaisesRegex(NoticeError, "private"):
                text(token)

    def test_rust_document_preflight_requires_the_target_specific_files(self):
        with tempfile.TemporaryDirectory() as directory:
            docs = Path(directory) / "Rust documents"
            (docs / "licenses").mkdir(parents=True)
            (docs / "COPYRIGHT-library.html").write_text("copyright", encoding="utf-8")
            for file in ("Apache-2.0.txt", "MIT.txt"):
                (docs / "licenses" / file).write_text("license", encoding="utf-8")
            self.assertEqual(rust_documents(None, docs, MSVC), docs)
            with self.assertRaisesRegex(NoticeError, "Use --rust-docs"):
                rust_documents(None, docs, GNU)

    def test_existing_output_directory_is_preserved_before_loading_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory) / "notices"
            out.mkdir()
            existing = out / "THIRD-PARTY-NOTICES.txt"
            existing.write_bytes(b"prior candidate")
            with self.assertRaisesRegex(NoticeError, "new notice output"):
                generate(SimpleNamespace(out_dir=out, source_commit="f" * 40))
            self.assertEqual(existing.read_bytes(), b"prior candidate")


class SDKTests(unittest.TestCase):
    def setUp(self):
        ctx = tempfile.TemporaryDirectory()
        self.addCleanup(ctx.cleanup)
        self.root = Path(ctx.name)
        locked = self.root / "package"
        (locked / "x64").mkdir(parents=True)
        self.native = {"webview2-com-sys": (locked, [])}
        self.loaders = {GNU: b"synthetic dynamic loader", MSVC: b"synthetic static loader"}
        self.license = b"Microsoft upstream license fixture\r\n"
        self.notice = b"Microsoft upstream notice fixture\r\n"
        for target, (member, _) in LOADERS.items():
            (locked / "x64" / Path(member).name).write_bytes(self.loaders[target])

    def sdk(self, *, version=SDK_VERSION, missing=None):
        path = self.root / "sdk.nupkg"
        entries = {
            SDK_ID + ".nuspec": f'<package xmlns="https://schemas.nuget.org"><metadata>'
                                f"<id>{SDK_ID}</id><version>{version}</version>"
                                f"<authors>Excluded, irrelevant package metadata</authors></metadata></package>",
            "LICENSE.txt": self.license, "NOTICE.txt": self.notice,
            **{member: self.loaders[target] for target, (member, _) in LOADERS.items()},
        }
        with ZipFile(path, "w") as archive:
            for name, data in entries.items():
                if name != missing:
                    archive.writestr(name, data)
        return path, digest(path.read_bytes())

    def test_gnu_and_msvc_use_the_corresponding_sdk_bytes_and_keep_vendor_files_exact(self):
        path, expected = self.sdk()
        for target, linkage in ((GNU, "dynamic"), (MSVC, "static")):
            with self.subTest(target=target):
                entry, files, proof = webview_sdk(path, expected, self.native, target)
                self.assertEqual(entry.version, SDK_VERSION)
                self.assertNotIn("Excluded", str(entry))
                self.assertEqual(files, {"WEBVIEW2-LICENSE.txt": self.license, "WEBVIEW2-NOTICE.txt": self.notice})
                self.assertEqual(proof["loaderLinkage"], linkage)
                self.assertEqual(proof["loaderSha256"], digest(self.loaders[target]))

    def test_wrong_sdk_hash_missing_notice_and_incompatible_sdk_version_fail(self):
        path, _ = self.sdk()
        with self.assertRaisesRegex(NoticeError, "SDK NuGet SHA-256"):
            webview_sdk(path, "0" * 64, self.native, GNU)
        path, expected = self.sdk(missing="NOTICE.txt")
        with self.assertRaisesRegex(NoticeError, "missing|Missing"):
            webview_sdk(path, expected, self.native, GNU)
        path, expected = self.sdk(version="1.0.0")
        with self.assertRaisesRegex(NoticeError, "identity"):
            webview_sdk(path, expected, self.native, GNU)

    def test_wrong_staged_or_locked_loader_fails(self):
        path, expected = self.sdk()
        selected = self.root / "loader"
        selected.write_bytes(self.loaders[GNU])
        with self.assertRaisesRegex(NoticeError, "selected WebView2 Loader"):
            webview_sdk(path, expected, self.native, MSVC, selected)
        locked = self.native["webview2-com-sys"][0] / "x64/WebView2LoaderStatic.lib"
        locked.write_bytes(b"changed")
        with self.assertRaisesRegex(NoticeError, "locked x64"):
            webview_sdk(path, expected, self.native, MSVC)


class FrontendTests(unittest.TestCase):
    def setUp(self):
        ctx = tempfile.TemporaryDirectory()
        self.addCleanup(ctx.cleanup)
        self.desktop = Path(ctx.name)
        self.modules = self.desktop / "node_modules"
        self.modules.mkdir()
        self.dist = self.desktop / "dist"
        (self.dist / "assets").mkdir(parents=True)
        (self.dist / "index.html").write_text("fixture", encoding="utf-8")
        (self.dist / "assets/index-fixture.js").write_text("modulepreload", encoding="utf-8")
        (self.dist / "assets/rolldown-runtime-fixture.js").write_text("fixture", encoding="utf-8")
        (self.desktop / "package.json").write_text(json.dumps({
            "dependencies": {"react-dom": "19.3.1"}, "devDependencies": {"vite": "8.3.8", "vitest": "5.1.0"},
        }), encoding="utf-8")
        lock = [
            "lockfileVersion: '9.0'", "", "packages:",
            "  react-dom@19.3.1:", "  scheduler@0.28.0:", "  scheduler@0.27.0:",
            "  vite@8.3.8:", "  rolldown@1.2.19:", "  vitest@5.1.0:", "", "snapshots:",
            "  react-dom@19.3.1(react@19.3.1):", "    dependencies:", "      scheduler: 0.28.0",
            "  scheduler@0.28.0: {}", "  scheduler@0.27.0: {}", "  vite@8.3.8:",
            "    dependencies:", "      rolldown: 1.2.19", "  rolldown@1.2.19: {}",
        ]
        (self.desktop / "pnpm-lock.yaml").write_text("\n".join(lock) + "\n", encoding="utf-8")
        for name, version, deps in (("react-dom", "19.3.1", {"scheduler": "^0.28.0"}),
                                    ("scheduler", "0.28.0", {}), ("vite", "8.3.8", {}),
                                    ("rolldown", "1.2.19", {}), ("vitest", "5.1.0", {})):
            folder = self.modules / name
            folder.mkdir()
            (folder / "package.json").write_text(json.dumps({
                "name": name, "version": version, "dependencies": deps, "license": "MIT",
                "author": "private@example.com", "repository": "https://github.com/origami00/internal",
            }), encoding="utf-8")
            (folder / "LICENSE").write_text("Upstream copyright", encoding="utf-8")

    def test_production_packages_and_emitted_helpers_only(self):
        result = frontend_components(self.desktop, self.dist)
        self.assertEqual({c.name for c in result}, {"react-dom", "scheduler", "vite", "rolldown"})
        self.assertNotIn("private@example.com", str(result))
        self.assertNotIn("origami00", str(result))

    def test_accepts_git_crlf_without_changing_frontend_inventory(self):
        before = frontend_components(self.desktop, self.dist)
        path = self.desktop / "pnpm-lock.yaml"
        original = path.read_bytes()
        disk = b"\xef\xbb\xbf" + original.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")
        path.write_bytes(disk)
        self.assertEqual(frontend_components(self.desktop, self.dist), before)
        self.assertEqual(path.read_bytes(), disk)

    def test_resolves_pnpm_links_and_rejects_unrelated_external_virtual_store(self):
        virtual = self.modules / ".pnpm/react-dom@19.3.1/node_modules/react-dom"
        virtual.parent.mkdir(parents=True)
        (self.modules / "react-dom").rename(virtual)
        link = self.modules / "react-dom"
        try:
            link.symlink_to(virtual, target_is_directory=True)
        except (OSError, NotImplementedError):
            self.skipTest("Directory links are unavailable on this host.")
        self.assertEqual(npm_path("react-dom", self.desktop, self.modules), virtual.resolve())
        self.assertIn("react-dom", {entry.name for entry in frontend_components(self.desktop, self.dist)})
        outside = self.desktop / "outside-store/scheduler"
        outside.parent.mkdir()
        (self.modules / "scheduler").rename(outside)
        (self.modules / "scheduler").symlink_to(outside, target_is_directory=True)
        with self.assertRaisesRegex(NoticeError, "outside the installed lock tree"):
            frontend_components(self.desktop, self.dist)

    def test_version_from_another_snapshot_cannot_pass_runtime_validation(self):
        manifest = self.modules / "scheduler/package.json"
        package = json.loads(manifest.read_text())
        package["version"] = "0.27.0"
        manifest.write_text(json.dumps(package), encoding="utf-8")
        with self.assertRaisesRegex(NoticeError, "differs from the release lock"):
            frontend_components(self.desktop, self.dist)


if __name__ == "__main__":
    unittest.main()
