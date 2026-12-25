#!/usr/bin/env python3
"""Build offline/online Ports ZIPs and the standard TAR.GZ from verified ARM64 ELF files."""
import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

def sha(data):
    return hashlib.sha256(data).hexdigest()

def arm64(path):
    with path.open("rb") as f:
        h = f.read(64)
    if len(h) < 64 or h[:6] != b"\x7fELF\x02\x01" or int.from_bytes(h[18:20], "little") != 183:
        raise ValueError(f"Not an AArch64 ELF: {path}")

def add(tar, name, data, mode=0o644):
    entry = tarfile.TarInfo(name)
    entry.size = len(data)
    entry.mode = mode
    entry.mtime = 0
    tar.addfile(entry, io.BytesIO(data))

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--analyzer", type=Path, required=True)
    p.add_argument("--manager", type=Path, required=True)
    p.add_argument("--abi-report", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    args = p.parse_args()
    arm64(args.analyzer)
    arm64(args.manager)
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--format-version", "1",
         "--filter-platform", "aarch64-unknown-linux-gnu"], text=True))
    nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
    required = set()
    pending = list(meta["workspace_members"])
    while pending:
        package_id = pending.pop()
        if package_id in required:
            continue
        required.add(package_id)
        pending.extend(dep["pkg"] for dep in nodes[package_id]["deps"]
                       if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]))
    versions = {p["name"]: p["version"] for p in meta["packages"] if p["source"] is None}
    version = versions["retrotree"]
    if not re.fullmatch(r"[0-9A-Za-z.+-]+", version):
        raise ValueError("Invalid version")
    args.output.mkdir(parents=True, exist_ok=True)
    name = f"retrotree-v{version}-rocknix-arm64.tar.gz"
    files = {
        "retrotree": args.analyzer.read_bytes(),
        "RetroTree.sh": Path("packaging/rocknix/RetroTree.sh").read_bytes(),
        "090-retrotree": Path("packaging/rocknix/090-retrotree").read_bytes(),
    }
    manifest = {
        "format_version": 1, "version": version, "platform": "rocknix",
        "architecture": "aarch64", "compatibility": {"integration": "rocknix-autostart-v1"},
        "files": [{"path": n, "size": len(b), "sha256": sha(b)} for n,b in files.items()],
    }
    archive = args.output / name
    with archive.open("wb") as output, gzip.GzipFile(filename="", fileobj=output, mode="wb", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            add(tar, "manifest.json", json.dumps(manifest, sort_keys=True).encode())
            for n,b in files.items():
                add(tar, n, b, 0o755)
    checksum = f"{sha(archive.read_bytes())}  {name}\n"
    (args.output / (name + ".sha256")).write_text(checksum, encoding="ascii")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        mgr = root / "retrotree-manager"
        mgr.mkdir()
        shutil.copyfile(args.manager, mgr / "retrotree-manager")
        shutil.copyfile("packaging/rocknix/RetroTree Manager.sh", root / "RetroTree Manager.sh")
        # Keep changelogs outside the analyzer TAR so Manager alpha.1's strict
        # package manifest and installed file set remain compatible.
        shutil.copyfile("manager/CHANGELOG.md", mgr / "CHANGELOG.md")
        shutil.copyfile("CHANGELOG.md", mgr / "RetroTree-CHANGELOG.md")
        for n in ["LICENSE", "THIRD_PARTY_NOTICES.md"]:
            shutil.copyfile(n, mgr / n)
        shutil.copyfile(args.abi_report, mgr / "ABI-report.txt")
        shutil.copyfile("assets/DejaVu-LICENSE.txt", mgr / "DejaVu-LICENSE.txt")
        shutil.copyfile("assets/material-symbols/LICENSE-APACHE-2.0.txt", mgr / "Material-Symbols-LICENSE.txt")
        # Include the exact working source used for this build, including new files.
        paths = subprocess.check_output(
            ["git", "ls-files", "-z", "--cached"], text=True).split("\0")
        # Include new project files while excluding unrelated untracked workspace data.
        paths += [str(f.as_posix()) for f in Path("manager").rglob("*") if f.is_file()]
        paths += ["scripts/package-manager.py", "packaging/rocknix/RetroTree Manager.sh",
                  "docs/MANAGER.md", "docs/MANAGER-LICENSES.md", "docs/manager-manifest.schema.json",
                  "CHANGELOG.md", "manager/CHANGELOG.md",
                  ".github/workflows/manager-release.yml", ".github/workflows/manager-resolve.yml"]
        with tarfile.open(mgr / "project-source.tar.gz", "w:gz") as source:
            for n in sorted(set(paths)):
                path = Path(n)
                if n and path.is_file() and not path.is_symlink() and not n.startswith((".cargo-home/", "target/")):
                    source.add(path, arcname=n, recursive=False)
        licdir = mgr / "third-party-licenses"
        licdir.mkdir()
        inventory = []
        for pkg in sorted(meta["packages"], key=lambda p:(p["name"],p["version"])):
            if not pkg["source"] or pkg["id"] not in required:
                continue
            directory = Path(pkg["manifest_path"]).parent
            names = [f for f in directory.iterdir() if f.is_file() and f.name.lower().startswith(
                ("license","licence","copying","notice","copyright","unlicense"))]
            if pkg.get("license_file"):
                names.append(directory / pkg["license_file"])
            if pkg["name"] == "sdl2-sys":
                names += [directory / f for f in ["SDL/LICENSE.txt","SDL/src/hidapi/LICENSE.txt",
                    "SDL/src/hidapi/LICENSE-bsd.txt","SDL/src/hidapi/LICENSE-gpl3.txt",
                    "SDL/src/hidapi/LICENSE-orig.txt","SDL/src/video/yuv2rgb/LICENSE"]]
            if not names or not pkg.get("license"):
                raise ValueError(f"Missing license: {pkg['name']}")
            dest = licdir / f"{pkg['name']}-{pkg['version']}"
            for f in names:
                out = dest / f.relative_to(directory)
                out.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(f, out)
            inventory.append(f"{pkg['name']} {pkg['version']}: {pkg['license']}")
        sysroot = Path(subprocess.check_output(["rustc","--print","sysroot"], text=True).strip())
        rustdocs = sysroot / "share/doc/rust"
        shutil.copyfile(rustdocs / "COPYRIGHT-library.html", licdir / "Rust-COPYRIGHT-library.html")
        shutil.copytree(rustdocs / "licenses", licdir / "Rust-licenses")
        (licdir / "INVENTORY.txt").write_text("\n".join(inventory)+"\n", encoding="utf-8")
        packages = mgr / "packages"
        packages.mkdir()
        shutil.copyfile(archive, packages / name)
        (packages / (name + ".sha256")).write_text(checksum, encoding="ascii")
        (packages / (name + ".managed.json")).write_text(
            json.dumps({"format": 1, "sha256": sha(archive.read_bytes())}) + "\n", encoding="ascii")
        for offline in [True, False]:
            out = args.output / f"retrotree-manager-v{versions['retrotree-manager']}-rocknix-arm64-{'offline' if offline else 'online'}.zip"
            with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
                for file in sorted(root.rglob("*")):
                    if file.is_file() and (offline or "packages" not in file.relative_to(root).parts):
                        relative = file.relative_to(root).as_posix()
                        info = zipfile.ZipInfo(relative)
                        info.compress_type = zipfile.ZIP_DEFLATED
                        executable = relative in ("RetroTree Manager.sh", "retrotree-manager/retrotree-manager")
                        info.external_attr = (0o100755 if executable else 0o100644) << 16
                        z.writestr(info, file.read_bytes())
    sums = []
    for f in sorted(args.output.iterdir()):
        if f.is_file() and f.name != "SHA256SUMS":
            sums.append(f"{sha(f.read_bytes())}  {f.name}")
    (args.output / "SHA256SUMS").write_text("\n".join(sums)+"\n", encoding="ascii")

if __name__ == "__main__":
    main()
