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
    if not isinstance(manifest, dict):
        raise ValueError("analyzer package manifest is not a JSON object")
    require_equal(
        "analyzer package manifest fields",
        set(manifest),
        {"format_version", "version", "platform", "architecture", "compatibility", "files"},
    )
    require_equal("analyzer package manifest version", manifest.get("version"), expected)
    if manifest.get("platform") != "rocknix" or manifest.get("architecture") != "aarch64":
        raise ValueError("analyzer package manifest platform or architecture mismatch")
    if manifest.get("format_version") != 1:
        raise ValueError("analyzer package manifest format mismatch")
    compatibility = manifest.get("compatibility")
    if not isinstance(compatibility, dict) or set(compatibility) != {"integration"}:
        raise ValueError("analyzer package manifest compatibility fields mismatch")
    if compatibility.get("integration") != "rocknix-autostart-v1":
        raise ValueError("analyzer package manifest integration mismatch")
    if not isinstance(manifest.get("files"), list):
        raise ValueError("analyzer package manifest files field is not a list")


def validate_managed_digest(manifest, digest):
    if not isinstance(manifest, dict):
        raise ValueError("offline Manager package receipt is not a JSON object")
    require_equal("offline Manager package receipt fields", set(manifest), {"format", "sha256"})
    require_equal("offline Manager package receipt format", manifest.get("format"), 1)
    require_equal("offline Manager package manifest SHA-256", manifest.get("sha256"), digest)


def validate_distribution_checksums(directory):
    directory = Path(directory)
    sums_path = directory / "SHA256SUMS"
    expected = {
        path.name: hashlib.sha256(path.read_bytes()).hexdigest()
        for path in directory.iterdir()
        if path.is_file() and path.name != "SHA256SUMS"
    }
    actual = {}
    for line in sums_path.read_text(encoding="ascii").splitlines():
        match = re.fullmatch(r"([0-9a-f]{64})  ([^/\\]+)", line)
        if not match:
            raise ValueError(f"invalid SHA256SUMS record: {line!r}")
        digest, name = match.groups()
        if name in actual:
            raise ValueError(f"duplicate SHA256SUMS entry: {name}")
        actual[name] = digest
    require_equal("SHA256SUMS file set", set(actual), set(expected))
    for name, digest in expected.items():
        require_equal(f"SHA256SUMS digest for {name}", actual[name], digest)
    print(f"PASS SHA256SUMS for {len(expected)} distribution files")


def validate_analyzer_package(package, expected):
    expected_name = f"retrotree-v{expected}-rocknix-arm64.tar.gz"
    require_equal("analyzer package filename", package.name, expected_name)
    digest = hashlib.sha256(package.read_bytes()).hexdigest()
    checksum_path = Path(f"{package}.sha256")
    checksum = checksum_path.read_text(encoding="ascii").strip().split()
    require_equal("analyzer checksum sidecar", checksum, [digest, expected_name])
    with tarfile.open(package, "r:gz") as archive:
        names = set(archive.getnames())
        required = {"manifest.json", "retrotree", "RetroTree.sh", "090-retrotree"}
        require_equal("analyzer package entries", names, required)
        manifest = json.load(archive.extractfile("manifest.json"))
        validate_analyzer_manifest(manifest, expected)
        file_records = manifest["files"]
        if any(
            not isinstance(record, dict) or not isinstance(record.get("path"), str)
            for record in file_records
        ):
            raise ValueError("analyzer package manifest contains an invalid file record")
        records = {record.get("path"): record for record in file_records}
        require_equal("analyzer package manifest file count", len(records), 3)
        for name in ("retrotree", "RetroTree.sh", "090-retrotree"):
            record = records.get(name)
            if record is None:
                raise ValueError(f"analyzer package manifest is missing file record {name!r}")
            require_equal(f"analyzer package file record fields for {name}", set(record), {"path", "size", "sha256"})
            payload = archive.extractfile(name).read()
            require_equal(f"analyzer package file size for {name}", record.get("size"), len(payload))
            require_equal(
                f"analyzer package file SHA-256 for {name}",
                record.get("sha256"),
                hashlib.sha256(payload).hexdigest(),
            )
    print(f"PASS analyzer package contents and manifest {expected}")


def validate_manager_archives(offline, online, manager_version, package):
    package_name = package.name
    package_digest = hashlib.sha256(package.read_bytes()).hexdigest()
    base = f"retrotree-manager-v{manager_version}-rocknix-arm64-"
    common = {
        "RetroTree Manager.sh",
        "retrotree-manager/retrotree-manager",
        "retrotree-manager/CHANGELOG.md",
        "retrotree-manager/RetroTree-CHANGELOG.md",
        "retrotree-manager/ABI-report.txt",
        "retrotree-manager/project-source.tar.gz",
        "retrotree-manager/third-party-licenses/INVENTORY.txt",
    }
    offline_package_path = f"retrotree-manager/packages/{package_name}"
    checksum_path = f"{offline_package_path}.sha256"
    receipt_path = f"{offline_package_path}.managed.json"

    require_equal("offline Manager archive filename", offline.name, base + "offline.zip")
    with zipfile.ZipFile(offline) as archive:
        names = set(archive.namelist())
        missing = (common | {offline_package_path, checksum_path, receipt_path}) - names
        if missing:
            raise ValueError(f"offline Manager archive is missing entries: {', '.join(sorted(missing))}")
        embedded_package = archive.read(offline_package_path)
        require_equal("offline embedded analyzer package", embedded_package, package.read_bytes())
        checksum = archive.read(checksum_path).decode("ascii").strip().split()
        require_equal("offline embedded analyzer checksum record", checksum, [package_digest, package_name])
        receipt = json.loads(archive.read(receipt_path))
        validate_managed_digest(receipt, package_digest)

    require_equal("online Manager archive filename", online.name, base + "online.zip")
    with zipfile.ZipFile(online) as archive:
        names = set(archive.namelist())
        missing = common - names
        if missing:
            raise ValueError(f"online Manager archive is missing entries: {', '.join(sorted(missing))}")
        if any(name.startswith("retrotree-manager/packages/") for name in names):
            raise ValueError("online Manager archive unexpectedly contains local packages")
    print(f"PASS offline and online Manager archive layouts for {manager_version}")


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

    validate_analyzer_package(args.analyzer_package, analyzer_expected)
    validate_manager_archives(
        args.manager_offline_archive,
        args.manager_online_archive,
        manager_cargo,
        args.analyzer_package,
    )
    validate_distribution_checksums(args.analyzer_package.parent)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ref", default="", help="selected Git ref, if any")
    parser.add_argument("--analyzer-manifest", type=Path, default=Path("Cargo.toml"))
    parser.add_argument("--manager-manifest", type=Path, default=Path("manager/Cargo.toml"))
    parser.add_argument("--analyzer", type=Path, required=True)
    parser.add_argument("--manager", type=Path, required=True)
    parser.add_argument("--analyzer-package", type=Path, required=True)
    parser.add_argument("--manager-offline-archive", type=Path, required=True)
    parser.add_argument("--manager-online-archive", type=Path, required=True)
    args = parser.parse_args()
    try:
        verify(args)
    except (OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError, zipfile.BadZipFile, json.JSONDecodeError) as error:
        raise SystemExit(f"FAIL distribution version validation: {error}") from error


if __name__ == "__main__":
    main()
