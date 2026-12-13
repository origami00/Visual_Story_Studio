#!/usr/bin/env python3
"""Assemble offline license notices for the locked Windows x64 desktop release."""

import argparse
from dataclasses import dataclass
from hashlib import sha256
from html.parser import HTMLParser
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
from xml.etree import ElementTree
from zipfile import BadZipFile, ZipFile

from pe_dependencies import Image

GNU = "x86_64-pc-windows-gnu"
MSVC = "x86_64-pc-windows-msvc"
RUST = "1.100.0"
SDK_ID = "Microsoft.Web.WebView2"
SDK_VERSION = "1.0.3800.47"
LOADERS = {
    GNU: ("runtimes/win-x64/native/WebView2Loader.dll", "dynamic"),
    MSVC: ("build/native/x64/WebView2LoaderStatic.lib", "static"),
}
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
NOTICE_FILE = re.compile(r"(?:LICEN[SC]E|COPYING|COPYRIGHT|UNLICENSE|NOTICE|THIRD[-_ ]?PARTY[-_ ]?(?:LICEN[SC]ES?|NOTICES?))(?:[._ -].*)?", re.I)
PKG = re.compile(r"(?:@[a-z0-9_.-]+/)?[a-z0-9][a-z0-9_.-]*", re.I | re.ASCII)
VERSION = re.compile(r"[0-9][a-z0-9.+-]{0,63}", re.I | re.ASCII)
EXPRESSION = re.compile(r"[a-z0-9.()+/ -]{1,155}", re.I | re.ASCII)
PRIVATE = re.compile(r"(?i)(/home/[^\s/]+/|/workspace/|/Users/[^\s/]+/|[A-Z]:\\Users\\|origami00[/\\:]|Visual_Story_Studio|-----BEGIN [A-Z ]*PRIVATE KEY-----|\b(?:gh[pousr]_[a-z0-9]{20,}|github_pat_[a-z0-9_]{20,}))")
MAX_TEXT = 2 * 1024 * 1024
MAX_SDK = 32 * 1024 * 1024
MAX_PE = 192 * 1024 * 1024


class NoticeError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise NoticeError(message)


def digest(data):
    return sha256(data).hexdigest()


def full_hash(value):
    require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value), "Expected a full SHA-256.")
    return value


def verified_bytes(path, maximum):
    # Callers choose inputs explicitly. Open each once and bound reads before decoding.
    with path.open("rb") as stream:
        data = stream.read(maximum + 1)
    require(0 < len(data) <= maximum, "An input file is empty or exceeds its allowed size.")
    return data


def text(data):
    decoded = data.decode("utf-8-sig").replace("\r\n", "\n").replace("\r", "\n")
    require(not PRIVATE.search(decoded) and not any(ord(ch) < 32 and ch not in "\n\t" for ch in decoded),
            "A notice for public export contains private references or invalid text.")
    return decoded.strip() + "\n"


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode()


def command(argv, cwd, failure):
    env = {**os.environ, "CARGO_NET_OFFLINE": "true", "RUSTUP_TOOLCHAIN": RUST}
    result = subprocess.run(argv, cwd=cwd, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, check=False)
    require(result.returncode == 0, failure)
    return result.stdout


@dataclass
class Component:
    group: str
    name: str
    version: str
    license: str
    documents: list
    source: str = ""
    note: str = ""

    def __post_init__(self):
        require(not PRIVATE.search(self.name + self.version + self.license + self.source + self.note),
                "Unexpected private component metadata.")
        require(not any(ord(ch) < 32 for ch in self.name + self.version + self.license + self.source + self.note),
                "Unexpected multiline component metadata.")


def documents(root, declared_file=None):
    selected = {}
    if declared_file:
        declared = (root / declared_file).resolve(strict=True)
        require(declared.is_relative_to(root.resolve()) and declared.is_file(),
                "A package license file is outside its package.")
        selected[declared.name] = declared
    for entry in root.iterdir():
        if entry.is_file() and NOTICE_FILE.fullmatch(entry.name) and entry.suffix.lower() != ".spdx":
            require(entry.resolve().is_relative_to(root.resolve()), "A package notice is outside its package.")
            selected[entry.name] = entry
    return [(name, text(verified_bytes(path, MAX_TEXT))) for name, path in sorted(selected.items())]


def normal_graph(metadata):
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    require(root in packages and packages[root]["name"] == "vss-desktop-dev", "Unexpected Cargo root.")
    reached = set()
    pending = [root]
    while pending:
        key = pending.pop()
        if key in reached:
            continue
        package = packages[key]
        # Proc macros execute on the host. Normal dependencies of those macros
        # are tooling unless another runtime edge independently reaches them.
        if any("proc-macro" in target["kind"] for target in package["targets"]):
            continue
        reached.add(key)
        pending.extend(dep["pkg"] for dep in nodes[key]["deps"]
                       if any(kind["kind"] is None for kind in dep["dep_kinds"]))
    return [packages[key] for key in reached], nodes


def crate_fallback(package, registry, rust_docs):
    name = package["name"]
    license = package["license"]
    if name in {"webview2-com", "webview2-com-sys"} and license == "MIT":
        template = text(verified_bytes(rust_docs / "licenses/MIT.txt", MAX_TEXT))
        template = template.replace("Copyright (c) <year> <copyright holders>\n", "")
        return [("Canonical MIT terms", template)], "The archive declares MIT and omits a separate license file."
    if name == "selectors" and license == "MPL-2.0":
        return [("MPL-2.0", text(verified_bytes(registry / "cssparser-0.37.0/LICENSE", MAX_TEXT)))], (
            "The archive omits a separate license file. The public source package above provides the covered files."
        )
    if name == "alloc-stdlib" and license == "BSD-3-Clause":
        template = text(verified_bytes(registry / "brotli-9.1.1/LICENSE.BSD-3-Clause", MAX_TEXT))
        start = template.index("Redistribution and use in source and binary forms")
        return [("Canonical BSD-3-Clause terms", template[start:])], (
            "The archive declares BSD-3-Clause and omits a separate license or copyright file. See the exact public source package."
        )
    raise NoticeError(f"No license text or documented fallback for {name}.")


def rust_components(desktop, rust_docs, target):
    manifest = desktop / "src-tauri/Cargo.toml"
    metadata = json.loads(command(
        ["cargo", "metadata", "--manifest-path", str(manifest), "--locked", "--offline",
         "--filter-platform", target, "--format-version", "1"], desktop,
        f"Offline Cargo metadata failed for {target}. During build preparation, fetch the locked packages for this target.",
    ))
    packages, nodes = normal_graph(metadata)
    lock = tomllib.loads(verified_bytes(manifest.with_name("Cargo.lock"), MAX_TEXT).decode())
    locked = {(item["name"], item["version"]): item for item in lock["package"] if item.get("source") == REGISTRY}
    components, native, fallbacks = [], {}, []
    for package in sorted(packages, key=lambda item: (item["name"], item["version"])):
        name, version, license = package["name"], package["version"], package["license"]
        if package["source"] is None:
            require(name in {"vss-desktop-dev", "vss-desktop-runner"}, "Unexpected local runtime package.")
            continue
        require(PKG.fullmatch(name) and VERSION.fullmatch(version) and license and EXPRESSION.fullmatch(license)
                and package["source"] == REGISTRY and (name, version) in locked,
                "Unexpected Cargo package identity or license declaration.")
        full_hash(locked[name, version]["checksum"])
        directory = Path(package["manifest_path"]).parent
        crate_docs = documents(directory, package.get("license_file"))
        note = ""
        if not crate_docs:
            crate_docs, note = crate_fallback(package, directory.parent, rust_docs)
            fallbacks.append(name)
        source = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
        components.append(Component("Rust runtime dependency", name, version, license, crate_docs, source, note))
        if name in {"webview2-com-sys", "libsqlite3-sys"}:
            native[name] = (directory, nodes[package["id"]]["features"])
    return components, native, sorted(fallbacks)


def npm_manifest(path):
    package = json.loads(verified_bytes(path / "package.json", MAX_TEXT))
    require(PKG.fullmatch(package["name"]) and VERSION.fullmatch(package["version"])
            and EXPRESSION.fullmatch(package["license"]), "Invalid installed npm metadata.")
    return package


def npm_path(name, origin, modules):
    require(PKG.fullmatch(name), "Unexpected npm dependency identity.")
    for parent in (origin, *origin.parents):
        candidate = parent / "node_modules" / name
        if candidate.is_dir():
            resolved = candidate.resolve()
            require(resolved.is_relative_to(modules), "An npm dependency resolves outside the installed lock tree.")
            return resolved
    raise NoticeError(f"The locked npm dependency {name} is not installed.")


def frontend_components(desktop, dist):
    manifest = json.loads(verified_bytes(desktop / "package.json", MAX_TEXT))
    lock = verified_bytes(desktop / "pnpm-lock.yaml", MAX_TEXT).decode("utf-8-sig").replace("\r\n", "\n")
    _, packages_header, remainder = lock.partition("\npackages:\n")
    package_rows, snapshots_header, snapshots = remainder.partition("\nsnapshots:\n")
    require(packages_header and snapshots_header, "The pnpm lock is missing its packages or snapshots section.")
    locked = {m.group(1).strip("'\"") for m in re.finditer(r"(?m)^  (\S.*):$", package_rows)}
    snapshot_header = re.compile(r"(?m)^  (\S.*?):(?: \{\})?$")
    starts = list(snapshot_header.finditer(snapshots))
    versions = {}
    for index, match in enumerate(starts):
        name = match.group(1).strip("'\"").split("(", 1)[0]
        body = snapshots[match.end():starts[index+1].start()] if index+1 < len(starts) else snapshots[match.end():]
        deps = {}
        for item in re.finditer(r"(?m)^      (\S.*?): ([^\s]+)$", body):
            deps[item.group(1).strip("'\"")] = item.group(2).strip("'\"").split("(", 1)[0]
        versions.setdefault(name, []).append(deps)
    modules = (desktop / "node_modules").resolve(strict=True)
    components, visited = [], set()
    pending = [(name, desktop, version, "Frontend runtime") for name, version in manifest["dependencies"].items()]
    # These two build tools emit pieces of their own code into the release.
    entry_files = list((dist / "assets").glob("index-*.js"))
    require((dist / "index.html").is_file() and entry_files, "The built release frontend is unavailable.")
    if any(b"modulepreload" in verified_bytes(path, 16 * 1024 * 1024) for path in entry_files):
        pending.append(("vite", desktop, manifest["devDependencies"]["vite"], "Embedded frontend helper"))
    if any((dist / "assets").glob("rolldown-runtime-*.js")):
        vite = npm_path("vite", desktop, modules)
        vite_key = f"vite@{manifest['devDependencies']['vite']}"
        pinned_helper = {item.get("rolldown") for item in versions.get(vite_key, ())}
        require(len(pinned_helper) == 1 and None not in pinned_helper, "The emitted Rolldown helper version is ambiguous.")
        pending.append(("rolldown", vite, pinned_helper.pop(), "Embedded frontend helper"))
    while pending:
        name, parent, required_version, group = pending.pop()
        folder = npm_path(name, parent, modules)
        package = npm_manifest(folder)
        version, license = package["version"], package["license"]
        require(package["name"] == name and (required_version is None or version == required_version)
                and f"{name}@{version}" in locked, "An installed npm package differs from the release lock.")
        if (name, version) in visited:
            continue
        visited.add((name, version))
        supplied = documents(folder)
        require(supplied, f"The npm package {name} is missing license material.")
        components.append(Component(group, name, version, license, supplied))
        if group == "Frontend runtime":
            for child in package.get("dependencies", {}):
                pinned = {item.get(child) for item in versions.get(f"{name}@{version}", ())}
                require(len(pinned) == 1 and None not in pinned, "The npm lock contains an ambiguous runtime dependency.")
                pending.append((child, folder, pinned.pop(), group))
    return components


class NoticeHTML(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.body = False
        self.parts = []

    def handle_starttag(self, tag, attrs):
        if tag == "body":
            self.body = True
        if self.body and tag in {"br", "p", "div", "li", "h1", "h2", "h3", "pre"}:
            self.parts.append("\n")

    def handle_endtag(self, tag):
        if tag == "body":
            self.body = False

    def handle_data(self, data):
        if self.body:
            self.parts.append(data)


def native_components(native, rust_docs, target, mingw_docs):
    sqlite, features = native["libsqlite3-sys"]
    require("bundled" in features, "The Windows target does not use the expected bundled SQLite.")
    with (sqlite / "sqlite3/sqlite3.h").open("rb") as header:
        match = re.search(rb'^#define SQLITE_VERSION\s+"(\d+\.\d+\.\d+)"', header.read(64 * 1024), re.M)
    require(match is not None, "The bundled SQLite version was not found.")
    version = match[1].decode("ascii")
    html = NoticeHTML()
    html.feed(verified_bytes(rust_docs / "COPYRIGHT-library.html", MAX_TEXT).decode("utf-8"))
    rust_notice = text(re.sub(r"\n\s*\n\s*\n+", "\n\n", "".join(html.parts)).encode())
    components = [
        Component("Native runtime", "SQLite", version, "Public domain",
                  [("SQLite public-domain notice",
                    "SQLite is in the public domain. This release embeds the SQLite amalgamation from libsqlite3-sys.\n"
                    "The SQLite authors disclaim copyright in the SQLite source.\n")],
                  "https://www.sqlite.org/copyright.html"),
        Component("Native runtime", "Rust standard library", RUST, "Apache-2.0 OR MIT, with documented exceptions",
                  [(name, text(verified_bytes(rust_docs / "licenses" / name, MAX_TEXT)))
                   for name in ("Apache-2.0.txt", "MIT.txt")] + [("Rust standard library copyright notices", rust_notice)],
                  note="The upstream Rust standard library notices cover code across supported targets."),
    ]
    if target == GNU:
        require(mingw_docs is not None, "The GNU target needs the matching MinGW toolchain notice directory.")
        components.extend([
            Component("Native runtime", "MinGW-w64 runtime and startup materials", "Windows x64 GNU toolchain", "See upstream copyright notices",
                      [("MinGW-w64 copyright", text(verified_bytes(mingw_docs / "mingw-w64-x86-64-dev/copyright", MAX_TEXT)))],
                      note="These notices cover the linked target runtime and startup material."),
            Component("Native runtime", "GCC runtime", "GCC 14 target runtime", "GPL-3.0-or-later WITH GCC-exception-3.1",
                      [(name, text(verified_bytes(rust_docs / "licenses" / name, MAX_TEXT)))
                       for name in ("GPL-3.0-or-later.txt", "GCC-exception-3.1.txt")],
                      note="See the Runtime Library Exception for eligible compilation processes."),
        ])
    else:
        components.append(
            Component("Native runtime", "Microsoft Visual C++ runtime", "MSVC toolchain supplied",
                      "Microsoft Visual Studio and Visual C++ runtime redistribution terms", [],
                      "https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files",
                      "The MSVC build configures static Visual C++ runtime linking. Applicable terms are supplied with the Microsoft toolchain."),
        )
    return components


def webview_sdk(path, expected_hash, native, target, built_loader=None):
    loader_name, linkage = LOADERS[target]
    package = verified_bytes(path, MAX_SDK)
    require(digest(package) == full_hash(expected_hash), "The WebView2 SDK NuGet SHA-256 differs.")
    with ZipFile(io.BytesIO(package)) as archive:
        def member(name, limit):
            entries = [entry for entry in archive.infolist() if entry.filename == name]
            require(len(entries) == 1 and 0 < entries[0].file_size <= limit,
                    "Missing, duplicate or oversized WebView2 SDK member.")
            return archive.read(entries[0])
        xml = ElementTree.fromstring(member(SDK_ID + ".nuspec", MAX_TEXT))
        fields = {element.tag.split("}")[-1]: element.text for element in xml.iter()}
        require(fields.get("id") == SDK_ID and fields.get("version") == SDK_VERSION,
                "The WebView2 SDK package identity differs.")
        loader = member(loader_name, MAX_PE)
        files = {name: member(name, MAX_TEXT) for name in ("LICENSE.txt", "NOTICE.txt")}
    locked_loader = verified_bytes(native["webview2-com-sys"][0] / "x64" / Path(loader_name).name, MAX_PE)
    require(loader == locked_loader, "The WebView2 SDK Loader differs from the locked x64 dependency.")
    if built_loader is not None:
        require(verified_bytes(built_loader, MAX_PE) == loader, "The selected WebView2 Loader differs from the SDK.")
    component = Component("Native runtime", "Microsoft Edge WebView2 Loader", SDK_VERSION, "Microsoft SDK license",
                          [(name, text(data)) for name, data in sorted(files.items())],
                          f"https://www.nuget.org/packages/{SDK_ID}/{SDK_VERSION}",
                          f"This build uses the {linkage} x64 Loader. The Windows Evergreen WebView2 Runtime is a separate prerequisite.")
    copies = {"WEBVIEW2-" + name: data for name, data in files.items()}
    return component, copies, {"packageSha256": expected_hash, "loaderSha256": digest(loader),
                               "loaderSdkMember": loader_name, "loaderLinkage": linkage}


def render(components, inputs):
    entries = []
    unique = {}
    for part in sorted(components, key=lambda c: (c.group, c.name.casefold(), c.version)):
        row = [
            f"{part.group}: {part.name} {part.version}",
            f"License: {part.license}",
        ]
        if part.source:
            row.append(f"Upstream source or SDK: {part.source}")
        if part.note:
            row.append(part.note)
        for name, data in part.documents:
            id = digest(data.encode("utf-8"))
            unique[id] = data
            row.append(f"  {name} [SHA-256 {id}]")
        entries.append("\n".join(row))
    lines = [
        "Visual Story Studio | Third-Party Notices",
        f"Target: {inputs['target']}",
        f"Source revision recorded for this release: {inputs['sourceCommit']}",
        "This inventory covers locked production dependencies, emitted frontend helpers, and desktop runtime components.",
        "Contact details that appear inside third-party copyright or license notices are reproduced as upstream legal text.",
        "The Software, Rust, npm and SDK components retain their respective licenses.",
        "\n\n".join(entries),
        "LICENSE AND COPYRIGHT TEXTS",
    ]
    lines.extend(f"SHA-256 {id}\n{unique[id]}" for id in sorted(unique))
    return text("\n\n".join(lines).encode()).encode()


def rust_documents(desktop, override, target):
    if override is None:
        sysroot = command(
            ["rustc", "--print", "sysroot"], desktop,
            "The pinned Rust 1.100.0 toolchain could not report its sysroot.",
        )
        override = Path(os.fsdecode(sysroot.strip())) / "share/doc/rust"
    required = ["COPYRIGHT-library.html", "licenses/Apache-2.0.txt", "licenses/MIT.txt"]
    if target == GNU:
        required.extend(("licenses/GCC-exception-3.1.txt", "licenses/GPL-3.0-or-later.txt"))
    require(all((override / name).is_file() for name in required),
            "The Rust 1.100.0 standard library notices are unavailable. Use --rust-docs to supply them.")
    return override


def generate(args):
    require(re.fullmatch(r"[0-9a-f]{40}", args.source_commit), "Expected a full source commit.")
    require(not args.out_dir.exists() and not args.out_dir.is_symlink(), "Use a new notice output directory.")
    desktop = args.source_root.resolve() / "apps/desktop"
    dist = args.dist or desktop / "dist"
    rust_docs = rust_documents(desktop, args.rust_docs, args.target)
    crates, native, fallbacks = rust_components(desktop, rust_docs, args.target)
    npm = frontend_components(desktop, dist)
    sdk, files, sdk_hashes = webview_sdk(args.webview2_sdk, args.webview2_sdk_sha256, native, args.target, args.loader)
    runtimes = native_components(native, rust_docs, args.target, args.mingw_docs)
    inputs = {
        "sourceCommit": args.source_commit, "target": args.target, "rustToolchain": RUST,
        "cargoLockSha256": digest(verified_bytes(desktop / "src-tauri/Cargo.lock", MAX_TEXT)),
        "pnpmLockSha256": digest(verified_bytes(desktop / "pnpm-lock.yaml", MAX_TEXT)),
        "webview2": sdk_hashes,
    }
    if args.exe is not None:
        executable = verified_bytes(args.exe, MAX_PE)
        pe = Image(executable, "gui-exe")
        imports = set(pe.dependencies(1)) | set(pe.dependencies(13, delay=True))
        require(("webview2loader.dll" in imports) == (args.target == GNU),
                "The executable's WebView2 import linkage differs from the selected build target.")
        inputs["executableSha256"] = digest(executable)
    files["THIRD-PARTY-NOTICES.txt"] = render([*crates, *npm, *runtimes, sdk], inputs)
    result = {
        "format": "vss.desktop.release-notices.v1", "inputs": inputs,
        "counts": {"rustRegistry": len(crates), "frontend": len(npm), "native": len(runtimes) + 1},
        "canonicalLicenseFallbacks": fallbacks,
        "files": {name: {"bytes": len(data), "sha256": digest(data)} for name, data in sorted(files.items())},
    }
    args.out_dir.mkdir()
    for name, data in {**files, "notice-manifest.json": json_bytes(result)}.items():
        with (args.out_dir / name).open("xb") as stream:
            stream.write(data)
    return result


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Use Python 3.12+ on Windows, the installed Rust 1.100.0 Cargo toolchain, "
               "cached target dependencies, and an already built frontend. "
               "For a minimal Rust installation, supply the official Rust 1.100.0 documentation directory.",
    )
    parser.add_argument("--source-root", type=Path, required=True)
    parser.add_argument("--source-commit", required=True)
    parser.add_argument("--target", choices=(GNU, MSVC), default=GNU)
    parser.add_argument("--dist", type=Path, help="Built release frontend. Defaults to apps/desktop/dist.")
    parser.add_argument("--out-dir", type=Path, required=True, help="A new directory for notices and their hash record.")
    parser.add_argument("--webview2-sdk", type=Path, required=True)
    parser.add_argument("--webview2-sdk-sha256", required=True)
    parser.add_argument("--loader", type=Path,
                        help="Check the staged GNU Loader DLL or the MSVC static Loader library against the SDK.")
    parser.add_argument("--exe", type=Path, help="Bind the notices record to an already built executable.")
    parser.add_argument("--rust-docs", type=Path, help="Official Rust 1.100.0 standard library copyright and license directory.")
    parser.add_argument("--mingw-docs", type=Path, help="Required for GNU: target toolchain's usr/share/doc.")
    try:
        print(json_bytes(generate(parser.parse_args())).decode(), end="")
    except (OSError, ValueError, KeyError, TypeError, IndexError, BadZipFile, ElementTree.ParseError) as error:
        # Never expose machine-local paths or raw package metadata on failure.
        message = str(error) if isinstance(error, NoticeError) else "A required notice input was invalid or unavailable."
        parser.exit(1, f"Release notices: {message}\n")


if __name__ == "__main__":
    main()
