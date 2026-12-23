#!/usr/bin/env python3
"""Build a local release archive from a checked ARM64 binary and Cargo metadata."""
import argparse
import gzip
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("abi_report", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1",
         "--filter-platform", "aarch64-unknown-linux-gnu"], text=True))
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    required = set()
    pending = list(metadata["workspace_members"])
    while pending:
        package_id = pending.pop()
        if package_id in required:
            continue
        required.add(package_id)
        pending.extend(dep["pkg"] for dep in nodes[package_id]["deps"]
                       if any(kind["kind"] != "dev" for kind in dep["dep_kinds"]))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp) / "retrotree-rocknix-arm64"
        root.mkdir()
        for source, name in [
            (args.binary, "retrotree"), (args.abi_report, "ABI-report.txt"),
            (Path("LICENSE"), "LICENSE"),
            (Path("THIRD_PARTY_NOTICES.md"), "THIRD_PARTY_NOTICES.md"),
            (Path("assets/DejaVu-LICENSE.txt"), "DejaVu-LICENSE.txt"),
            (Path("assets/material-symbols/LICENSE-APACHE-2.0.txt"), "Material-Symbols-LICENSE-APACHE-2.0.txt"),
            (Path("packaging/rocknix/RetroTree.sh"), "RetroTree.sh"),
            (Path("packaging/rocknix/090-retrotree"), "090-retrotree"),
            (Path("docs/ROCKNIX.md"), "README-ROCKNIX.md"),
            (Path("docs/rocknix_esp.md"), "README-ROCKNIX-ES.md"),
        ]:
            shutil.copyfile(source, root / name)
        (root / "retrotree").chmod(0o755)
        (root / "RetroTree.sh").chmod(0o755)
        (root / "090-retrotree").chmod(0o755)
        inventory = []
        for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
            if not package["source"] or package["id"] not in required:
                continue
            license_name = package["license"]
            if not license_name:
                raise ValueError(f"Missing license declaration: {package['name']}")
            directory = Path(package["manifest_path"]).parent
            files = [p for p in directory.iterdir() if p.is_file() and
                     p.name.lower().startswith(("license", "licence", "copying", "notice", "copyright", "unlicense"))]
            if package["name"] == "sdl2-sys":
                files += [directory / "SDL/LICENSE.txt", directory / "SDL/src/hidapi/LICENSE.txt",
                          directory / "SDL/src/hidapi/LICENSE-bsd.txt",
                          directory / "SDL/src/hidapi/LICENSE-gpl3.txt",
                          directory / "SDL/src/hidapi/LICENSE-orig.txt",
                          directory / "SDL/src/video/yuv2rgb/LICENSE"]
            if package.get("license_file"):
                files.append(directory / package["license_file"])
            if not files:
                raise ValueError(f"No license text found: {package['name']}")
            dest = root / "third-party-licenses" / f"{package['name']}-{package['version']}"
            dest.mkdir(parents=True)
            for path in files:
                relative = path.relative_to(directory)
                target = dest / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, target)
            inventory.append(f"{package['name']} {package['version']}: {license_name}")
        (root / "third-party-licenses" / "INVENTORY.txt").write_text(
            "\n".join(inventory) + "\n", encoding="utf-8")
        sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
        rust_docs = sysroot / "share/doc/rust"
        shutil.copyfile(rust_docs / "COPYRIGHT-library.html", root / "third-party-licenses/Rust-COPYRIGHT-library.html")
        shutil.copytree(rust_docs / "licenses", root / "third-party-licenses/Rust-licenses")
        # Include the committed project source and lockfile with the binary.
        with gzip.open(root / "project-source.tar.gz", "wb") as stream:
            subprocess.run(["git", "archive", "--format=tar", "HEAD"], stdout=stream, check=True)
        with tarfile.open(args.output, "w:gz") as archive:
            archive.add(root, arcname=root.name)


if __name__ == "__main__":
    main()
