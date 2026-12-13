"""Verify project skills or install a pinned copy in a dedicated cloud home."""
import argparse
import hashlib
import json
import os
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / ".agents/skills"
MANIFEST = ROOT / "docs/development/cloud/skills.json"
EXPECTED = {"tdd", "playwright", "windows-desktop-e2e", "write-page"}


ECC = json.loads((ROOT / "docs/development/cloud/ecc.json").read_text(encoding="utf-8"))
EXPECTED.update(ECC["commands"])


def check(directory, files):
    for relative, digest in files.items():
        target = directory / relative
        if not target.is_file() or target.is_symlink() or not target.resolve().is_relative_to(directory.resolve()):
            raise SystemExit(f"Missing or redirected skill resource: {relative}")
        data = target.read_bytes()
        if target.suffix != ".png":
            data = data.replace(b"\r\n", b"\n")
        if hashlib.sha256(data).hexdigest() != digest:
            raise SystemExit(f"Skill checksum mismatch: {relative}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install", action="store_true", help="Install missing skills without overwriting user files")
    parser.add_argument("--destination", type=Path, default=Path.home() / ".agents/skills")
    parser.add_argument("--verify-ecc", action="store_true", help="Check the installed 328 native and 37 converted ECC entries")
    args = parser.parse_args()
    files = json.loads(MANIFEST.read_text(encoding="utf-8"))
    if {name.split("/")[0] for name in files} != EXPECTED:
        raise SystemExit("Unexpected skill set")
    for name in files:
        if ".." in Path(name).parts or Path(name).is_absolute() or "\\" in name:
            raise SystemExit("Unsafe skill path")
    check(SOURCE, files)
    for name in sorted(EXPECTED):
        key = name + "/SKILL.md"
        if key not in files or "description:" not in (SOURCE / key).read_text(encoding="utf-8").split("---")[1]:
            raise SystemExit(f"Invalid skill metadata: {name}")
    print("Verified", len(files), "files:", ", ".join(sorted(EXPECTED)))
    dest = args.destination.absolute()
    if args.verify_ecc:
        if len(ECC["native"]) != 328 or len(ECC["commands"]) != 37 or set(ECC["native"]) & set(ECC["commands"]):
            raise SystemExit("Unexpected ECC inventory")
        check(dest, files)
        check(dest, {name + "/SKILL.md": sha for name, sha in {**ECC["native"], **ECC["commands"]}.items()})
        print("ECC verified: 328 native, 37 command skills. Unique VSS + ECC:", len(set(ECC["native"]) | EXPECTED))
        return
    if not args.install:
        return
    if dest.is_symlink() or dest.parent.is_symlink():
        raise SystemExit("Do not install through a redirected skill directory")
    for name in EXPECTED:
        target = dest / name
        if target.is_symlink():
            raise SystemExit("Existing link: " + name)
        if target.exists():
            check(dest, {k: v for k, v in files.items() if k.startswith(name + "/")})
    for relative in sorted(files, key=lambda s: s.endswith("/SKILL.md")):
        target = dest / relative
        if target.exists():
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        if not target.resolve().is_relative_to(dest.resolve()):
            raise SystemExit("Destination escaped skill directory")
        with (SOURCE / relative).open("rb") as src, target.open("xb") as out:
            if target.suffix == ".sh":
                out.write(src.read().replace(b"\r\n", b"\n"))
            else:
                shutil.copyfileobj(src, out)
        if target.suffix == ".sh":
            target.chmod(0o755)
    check(dest, files)
    wrapper = dest / "playwright/scripts/playwright_cli.sh"
    if os.name != "nt" and not os.access(wrapper, os.X_OK):
        raise SystemExit("Playwright wrapper is not executable")
    print("Verified installation:", dest)


if __name__ == "__main__":
    main()
