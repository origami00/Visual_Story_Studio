#!/usr/bin/env python3
"""Make the Windows x64 download ZIP without altering the verified program."""
import argparse
from importlib.util import module_from_spec, spec_from_file_location
from io import BytesIO
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile
import time
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile, ZipInfo

from pe_dependencies import Image
from portable_pe import gnu_metadata, require
import release_notices as notices

spec = spec_from_file_location("windows_portable", Path(__file__).with_name("windows-portable.py"))
portable = module_from_spec(spec)
spec.loader.exec_module(portable)
read, digest = portable.read_regular, portable.full_hash
ROOT = portable.ROOT
PRODUCT = "Visual Story Studio"
PROGRAM = PRODUCT + ".exe"
LOADER = "WebView2Loader.dll"
SDK_HASH = "56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db"
LOADER_HASH = "86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5"
# OS imports only. In particular, don't silently drop a Visual C++ or MinGW
# redistributable, or accept a local DLL named like an operating system DLL.
# The project path guard uses CfGetSyncRootInfoByHandle from CldApi.dll
# (Windows 10 1709+). Never ship a local replacement for that system API.
WINDOWS_LIBS = frozenset(name + ".dll" for name in """
advapi32 bcrypt bcryptprimitives cabinet cfgmgr32 cldapi combase comctl32 comdlg32 crypt32
cryptbase cryptsp d2d1 d3d11 dcomp dbghelp dnsapi dwmapi dwrite dxgi gdi32
gdiplus hid imm32 iphlpapi kernel32 kernelbase mpr msvcrt ncrypt netapi32
normaliz ntdll ole32 oleacc oleaut32 powrprof propsys psapi rpcrt4 runtimeobject
secur32 setupapi shell32 shcore shlwapi user32 userenv usp10 uxtheme version
wbemuuid windowscodecs winhttp wininet winmm winspool wintrust wldap32 ws2_32 wtsapi32
""".split())
API_SET = re.compile(r"api-ms-win-(?:core|crt|security|eventing|service|ntuser|com)-[a-z0-9-]+-l\d+-\d+-\d+\.dll")


def imports(raw, kind):
    image = Image(raw, kind)
    return set(image.dependencies(1)) | set(image.dependencies(13, delay=True))


def audit_program(program, loader):
    deps = imports(program, "gui-exe")
    require((LOADER.lower() in deps) == (loader is not None), "Unexpected WebView2 Loader linkage.")
    if loader is not None:
        require(digest(loader) == LOADER_HASH, "Unexpected WebView2 Loader digest.")
        deps.remove(LOADER.lower())
        deps.update(imports(loader, "dll"))
    unknown = sorted(name for name in deps - WINDOWS_LIBS if not API_SET.fullmatch(name))
    require(not unknown, "Unaccounted for Windows dependencies: " + ", ".join(unknown))
    require("kernel32.dll" in deps, "Missing Windows system imports.")
    return sorted(deps)


def readme(version, development_source=None):
    if development_source is not None:
        require(portable.is_hex(development_source, 40), "Invalid Development source.")
        message = f"""Visual Story Studio {version}  ·  Windows x64 开发试用版
源码提交 {development_source}

本包仅供验证，尚未完成 Windows 10/11 实机验收。
请将文件完整解压到新目录，保留原有程序和项目备份。
应用沿用 Development 身份，建议在独立 Windows 测试账户下试用。

1. 确认系统已安装 Microsoft Edge WebView2 Runtime。
2. 双击 Visual Story Studio.exe，点「新建项目」。
3. 在本机固定 NTFS 磁盘上选择可写空文件夹，使用合成稿件。
4. 新建作品，写入几段文字，确认保存后退出，再打开项目核对。

请勿用真实作品测试或升级已有项目。工作目录应位于云同步目录之外。
同步目录检查依赖 Windows 10 版本 1709 起提供的 CldApi.dll 系统接口。
https://developer.microsoft.com/microsoft-edge/webview2/
"""
        return message.replace("\n", "\r\n").encode("utf-8-sig")
    message = f"""Visual Story Studio {version}  ·  Windows x64

1. 将压缩包完整解压到本机文件夹，双击 Visual Story Studio.exe。
2. 点击「新建项目」，选择本机 NTFS 磁盘上的一个可写空文件夹。
3. 新建作品，开始写作。保存后可在「本机项目」中重新打开。

项目保存在你选择的文件夹中。请保留完整目录及本机登记，升级前先备份。
已有项目如提示升级，请先核对项目路径和版本。升级后旧版可能无法打开。

系统需要 Microsoft Edge WebView2 Runtime。
https://developer.microsoft.com/microsoft-edge/webview2/
"""
    return message.replace("\n", "\r\n").encode("utf-8-sig")


def checked_msvc(candidate, proof, source, version, rows):
    record = portable.strict_json(read(proof, portable.MAX_JSON))
    require(isinstance(record, dict) and portable.is_hex(record.get("archiveSha256")),
            "Missing Windows verification record.")
    report, payload, _ = portable.verify_archive(candidate, record["archiveSha256"], source)
    exe = payload[portable.EXE]
    require(portable.manifest_for(exe, version, source, rows) == report["manifest"],
            "The MSVC build differs from this checkout.")
    require(type(record.get("debugPort")) is int and type(record.get("exitCode")) is int
            and isinstance(record.get("webview"), dict) and record["webview"].get("width", 0) > 0
            and record["webview"].get("height", 0) > 0 and record["webview"].get("scale", 0) > 0
            and record.get("commit") == source and record.get("exeSha256") == digest(exe)
            and record.get("schema") == len(rows) and record.get("cli") is True
            and record.get("nativeClose") is True and record.get("projectCenter") is True
            and record.get("transport") == "webview2-controller"
            and record.get("debugPort") == 0 and record.get("exitCode") == 0
            and record.get("ipc") == {"listProjects": 0, "registeredProjects": 0, "invalidRegistrations": 0},
            "The Windows exercise did not establish a successful isolated run.")
    return exe


def checked_gnu(executable, source, version, rows):
    exe = read(executable, portable.MAX_EXE)
    product_version, stamp = gnu_metadata(exe, portable.APP_ID)
    require(product_version == version and
            stamp == f"VSS-DOWNLOAD-GNU:{source}:{digest(portable.json_bytes(rows))}".encode("ascii"),
            "GNU version, source or migration checksums differ.")
    return exe


def publish_archive(output, files, timestamp, development_source=None):
    """Create exclusively. Check the central directory and every body before publication."""
    required = {PROGRAM, "README.txt", "LICENSE.txt", "ThirdPartyNotices.txt"}
    require(set(files) in (required, required | {LOADER}) and all(files.values()),
            "Unexpected or empty Windows download member.")
    folder = PRODUCT
    if development_source is not None:
        require(portable.is_hex(development_source, 40), "Invalid Development source.")
        folder = f"{PRODUCT} Development {development_source[:10]}"
    portable.directory_path(output.parent)
    require(not output.exists() and not output.is_symlink(), "The output already exists.")
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        path = Path(tmp) / "verified.zip"
        with ZipFile(path, "x") as archive:
            for name, raw in files.items():
                entry = ZipInfo(f"{folder}/{name}", time.gmtime(timestamp)[:6])
                entry.create_system = 3
                entry.external_attr = (stat.S_IFREG | (0o755 if name == PROGRAM else 0o644)) << 16
                archive.writestr(entry, raw, compress_type=ZIP_DEFLATED, compresslevel=9)
        with path.open("rb+") as stream:
            os.fsync(stream.fileno())
        raw = read(path, portable.MAX_ARCHIVE + 10 * 1024 * 1024)
        with ZipFile(BytesIO(raw)) as archive:
            require(archive.namelist() == [f"{folder}/{n}" for n in files], "Unexpected archive members.")
            for name, contents in files.items():
                require(archive.read(f"{folder}/{name}") == contents, f"Read-back mismatch for {name}.")
        os.link(path, output)
        portable.flush_directory(output.parent)
        return digest(raw)


def build(args):
    source = args.source_commit
    # Verify the original application checkout, even when the distribution
    # tooling is maintained separately from the tested source revision.
    root = portable.directory_path(args.source_root)
    version, rows = portable.source_metadata(root, source)
    require(not subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=all"], cwd=root),
            "Use a clean source checkout.")
    development_source = source if args.development else None
    edition = f"-Development-{source[:10]}" if args.development else ""
    output = args.out_dir / f"Visual-Story-Studio-{version}{edition}-Windows-x64.zip"
    portable.directory_path(output.parent)
    if args.candidate:
        require(args.proof and not args.loader, "An MSVC archive needs its verification record and no local DLL.")
        exe = checked_msvc(args.candidate, args.proof, source, version, rows)
        loader, target = None, notices.MSVC
    else:
        require(args.loader and not args.proof, "A GNU executable requires the matching x64 WebView2 Loader.")
        exe = checked_gnu(args.gnu_exe, source, version, rows)
        loader, target = read(args.loader, 1024 * 1024), notices.GNU
    dependencies = audit_program(exe, loader)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        temp = Path(temp)
        program = temp / PROGRAM
        portable.write_bytes(program, exe)
        notice_dir = temp / "licenses"
        result = notices.generate(argparse.Namespace(
            source_root=root, source_commit=source, dist=args.dist, target=target, out_dir=notice_dir,
            webview2_sdk=args.webview2_sdk, webview2_sdk_sha256=SDK_HASH, exe=program,
            loader=args.loader, rust_docs=args.rust_docs, mingw_docs=args.mingw_docs))
        text = read(notice_dir / "THIRD-PARTY-NOTICES.txt", 10 * 1024 * 1024)
        require(result["inputs"]["executableSha256"] == digest(exe)
                and result["files"]["THIRD-PARTY-NOTICES.txt"]["sha256"] == digest(text),
                "Notices must refer to this binary.")
        files = {PROGRAM: exe}
        if loader is not None:
            files[LOADER] = loader
        files.update({"README.txt": readme(version, development_source), "LICENSE.txt": read(root / "LICENSE", 128 * 1024),
                      "ThirdPartyNotices.txt": text})
        timestamp = int(subprocess.check_output(["git", "show", "-s", "--format=%ct", source], cwd=root))
        sha = publish_archive(output, files, timestamp, development_source)
    return {"archive": output.name, "sha256": sha, "source": source, "version": version,
            "target": target, "schema": len(rows), "windowsImports": dependencies,
            "members": {name: {"bytes": len(body), "sha256": digest(body)} for name, body in files.items()}}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--source-root", type=Path, default=ROOT,
                   help="Clean application checkout at --source-commit. Defaults to this repository.")
    p.add_argument("--source-commit", required=True)
    p.add_argument("--development", action="store_true",
                   help="Label a trial ZIP, extraction directory and instructions with the source revision.")
    source = p.add_mutually_exclusive_group(required=True)
    source.add_argument("--candidate", type=Path, help="MSVC ZIP from windows-package.mjs.")
    source.add_argument("--gnu-exe", type=Path, help="Cross-built Windows GNU program with its dedicated stamp.")
    p.add_argument("--proof", type=Path, help="MSVC verified.json from the same trusted workflow run.")
    p.add_argument("--loader", type=Path, help="GNU WebView2Loader.dll from the build directory.")
    p.add_argument("--webview2-sdk", type=Path, required=True)
    p.add_argument("--mingw-docs", type=Path)
    p.add_argument("--rust-docs", type=Path)
    p.add_argument("--dist", type=Path)
    p.add_argument("--out-dir", type=Path, required=True)
    args = p.parse_args()
    try:
        print(json.dumps(build(args), indent=2, sort_keys=True))
    except (OSError, ValueError, subprocess.CalledProcessError, BadZipFile) as exc:
        p.exit(1, f"Windows download: {exc}\n")


if __name__ == "__main__":
    main()
