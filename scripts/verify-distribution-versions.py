#!/usr/bin/env python3
"""Cross-check Cargo, executable, and ROCKNIX distribution versions."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib
import zipfile


SEMVER = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
)


def cargo_version(manifest):
    with Path(manifest).open("rb") as stream:
        return tomllib.load(stream)["package"]["version"]


def analyzer_expected_version(ref, cargo):
    """Use a selected release tag when present, otherwise the Cargo version."""
    tag = None
    if ref.startswith("refs/tags/"):
        tag = ref.removeprefix("refs/tags/")
    elif SEMVER.fullmatch(ref.removeprefix("v")) and ref.startswith("v"):
        tag = ref
    if tag is None:
        return cargo
    if not tag.startswith("v") or tag[1:] != cargo:
        raise ValueError(f"selected publication tag '{tag}' does not match analyzer Cargo version '{cargo}'")
    return tag[1:]


def executable_version(path, expected_name):
    output = subprocess.check_output([str(path), "--version"], text=True).strip()
    expected_prefix = expected_name + " "
    if not output.startswith(expected_prefix):
        raise ValueError(f"{path} reported unexpected version output: {output!r}")
    return output[len(expected_prefix):]


def require_equal(label, actual, expected):
    if actual != expected:
        raise ValueError(f"{label} mismatch: expected {expected!r}, got {actual!r}")


def validate_analyzer_manifest(manifest, expected):
    require_equal("analyzer package manifest version", manifest.get("version"), expected)
    if manifest.get("platform") != "rocknix" or manifest.get("architecture") != "aarch64":
        raise ValueError("analyzer package manifest platform or architecture mismatch")


def validate_managed_digest(manifest, digest):
    require_equal("offline Manager package manifest SHA-256", manifest.get("sha256"), digest)


def verify(args):
    analyzer_cargo = cargo_version(args.analyzer_manifest)
    manager_cargo = cargo_version(args.manager_manifest)
    if not SEMVER.fullmatch(analyzer_cargo):
        raise ValueError(f"invalid analyzer Cargo version: {analyzer_cargo!r}")
    if not SEMVER.fullmatch(manager_cargo):
        raise ValueError(f"invalid Manager Cargo version: {manager_cargo!r}")

    analyzer_expected = analyzer_expected_version(args.ref, analyzer_cargo)
    analyzer_binary = executable_version(args.analyzer, "retrotree")
    manager_binary = executable_version(args.manager, "retrotree-manager")
    checks = [
        ("analyzer Cargo/tag", analyzer_cargo, analyzer_expected),
        ("analyzer executable", analyzer_binary, analyzer_expected),
        ("Manager executable", manager_binary, manager_cargo),
    ]
    for label, actual, expected in checks:
        require_equal(f"{label} version", actual, expected)
        print(f"PASS {label} version {actual}")

    package_name = f"retrotree-v{analyzer_expected}-rocknix-arm64.tar.gz"
    require_equal("analyzer package filename", args.analyzer_package.name, package_name)
    with tarfile.open(args.analyzer_package, "r:gz") as archive:
        try:
            package_manifest = json.load(archive.extractfile("manifest.json"))
        except (KeyError, TypeError) as error:
            raise ValueError("analyzer package does not contain a readable manifest.json") from error
    validate_analyzer_manifest(package_manifest, analyzer_expected)
    print(f"PASS analyzer distribution manifest version {analyzer_expected}")

    manager_archive_name = f"retrotree-manager-v{manager_cargo}-rocknix-arm64-offline.zip"
    require_equal("Manager archive filename", args.manager_archive.name, manager_archive_name)
    managed_path = f"packages/{package_name}.managed.json"
    with zipfile.ZipFile(args.manager_archive) as archive:
        try:
            managed_manifest = json.loads(archive.read(managed_path))
        except KeyError as error:
            raise ValueError(f"offline Manager archive is missing {managed_path}") from error
    package_digest = hashlib.sha256(args.analyzer_package.read_bytes()).hexdigest()
    validate_managed_digest(managed_manifest, package_digest)
    print(f"PASS Manager distribution version {manager_cargo} and embedded analyzer package digest")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ref", default="", help="selected Git ref, if any")
    parser.add_argument("--analyzer-manifest", type=Path, default=Path("Cargo.toml"))
    parser.add_argument("--manager-manifest", type=Path, default=Path("manager/Cargo.toml"))
    parser.add_argument("--analyzer", type=Path, required=True)
    parser.add_argument("--manager", type=Path, required=True)
    parser.add_argument("--analyzer-package", type=Path, required=True)
    parser.add_argument("--manager-archive", type=Path, required=True)
    args = parser.parse_args()
    try:
        verify(args)
    except (OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError, zipfile.BadZipFile, json.JSONDecodeError) as error:
        raise SystemExit(f"FAIL distribution version validation: {error}") from error


if __name__ == "__main__":
    main()
