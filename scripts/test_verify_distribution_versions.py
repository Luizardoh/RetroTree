"""Dependency-free regression tests for package version derivation."""
import importlib.util
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile


SCRIPT = Path(__file__).with_name("verify-distribution-versions.py")
SPEC = importlib.util.spec_from_file_location("verify_distribution_versions", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class DistributionVersionTests(unittest.TestCase):
    def test_release_tag_is_the_analyzer_expectation(self):
        version = "0.1.0-alpha.6.5.2"
        self.assertEqual(MODULE.analyzer_expected_version(f"refs/tags/v{version}", version), version)

    def test_experimental_branch_uses_analyzer_cargo_version(self):
        version = "0.1.0-alpha.6.5.2"
        self.assertEqual(MODULE.analyzer_expected_version("refs/heads/main", version), version)
        self.assertEqual(MODULE.analyzer_expected_version("", version), version)

    def test_mismatched_release_tag_fails_against_cargo(self):
        with self.assertRaisesRegex(ValueError, "does not match analyzer Cargo version"):
            MODULE.analyzer_expected_version("refs/tags/v0.1.0-alpha.6.5.1", "0.1.0-alpha.6.5.2")

    def test_analyzer_manifest_checks_version_and_platform(self):
        good = {
            "format_version": 1,
            "version": "1.2.3",
            "platform": "rocknix",
            "architecture": "aarch64",
            "compatibility": {"integration": "rocknix-autostart-v1"},
            "files": [],
        }
        MODULE.validate_analyzer_manifest(good, "1.2.3")
        with self.assertRaisesRegex(ValueError, "manifest version"):
            MODULE.validate_analyzer_manifest({**good, "version": "1.2.4"}, "1.2.3")
        with self.assertRaisesRegex(ValueError, "platform or architecture"):
            MODULE.validate_analyzer_manifest({**good, "architecture": "x86_64"}, "1.2.3")

    def test_offline_manager_manifest_checks_analyzer_digest(self):
        MODULE.validate_managed_digest({"format": 1, "sha256": "a" * 64}, "a" * 64)
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            MODULE.validate_managed_digest({"format": 1, "sha256": "b" * 64}, "a" * 64)

    def test_manager_archive_validation_uses_real_root_prefix_for_both_variants(self):
        manager_version = "0.1.0-alpha.1"
        analyzer_version = "0.1.0-alpha.6.5.2"
        package_name = f"retrotree-v{analyzer_version}-rocknix-arm64.tar.gz"
        package_data = b"controlled analyzer package fixture"
        digest = hashlib.sha256(package_data).hexdigest()
        common = [
            "RetroTree Manager.sh",
            "retrotree-manager/retrotree-manager",
            "retrotree-manager/CHANGELOG.md",
            "retrotree-manager/RetroTree-CHANGELOG.md",
            "retrotree-manager/ABI-report.txt",
            "retrotree-manager/project-source.tar.gz",
            "retrotree-manager/third-party-licenses/INVENTORY.txt",
        ]
        with tempfile.TemporaryDirectory(prefix="retrotree-manager-zip-fixture-") as temporary:
            root = Path(temporary)
            package = root / package_name
            package.write_bytes(package_data)
            offline = root / f"retrotree-manager-v{manager_version}-rocknix-arm64-offline.zip"
            with zipfile.ZipFile(offline, "w") as archive:
                for name in common:
                    archive.writestr(name, b"fixture")
                archive.writestr(f"retrotree-manager/packages/{package_name}", package_data)
                archive.writestr(
                    f"retrotree-manager/packages/{package_name}.sha256",
                    f"{digest}  {package_name}\n",
                )
                archive.writestr(
                    f"retrotree-manager/packages/{package_name}.managed.json",
                    json.dumps({"format": 1, "sha256": digest}),
                )
            online = root / f"retrotree-manager-v{manager_version}-rocknix-arm64-online.zip"
            with zipfile.ZipFile(online, "w") as archive:
                for name in common:
                    archive.writestr(name, b"fixture")
            MODULE.validate_manager_archives(offline, online, manager_version, package)

    def test_distribution_checksum_manifest_matches_all_files(self):
        with tempfile.TemporaryDirectory(prefix="retrotree-sums-fixture-") as temporary:
            root = Path(temporary)
            payload = root / "distribution.zip"
            payload.write_bytes(b"distribution fixture")
            digest = hashlib.sha256(payload.read_bytes()).hexdigest()
            (root / "SHA256SUMS").write_text(f"{digest}  {payload.name}\n", encoding="ascii")
            MODULE.validate_distribution_checksums(root)
            payload.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "SHA256SUMS digest"):
                MODULE.validate_distribution_checksums(root)

    def test_real_packager_outputs_match_offline_online_validator_contract(self):
        repo = SCRIPT.parent.parent
        rustc = shutil.which("rustc")
        if not rustc or not shutil.which("cargo") or not shutil.which("git"):
            self.skipTest("Cargo, rustc, and Git are required for the packager integration test")
        sysroot = Path(subprocess.check_output([rustc, "--print", "sysroot"], text=True).strip())
        rust_docs = sysroot / "share" / "doc" / "rust"
        if not (rust_docs / "COPYRIGHT-library.html").is_file():
            self.skipTest("the rust-docs toolchain component is required by the real packager")
        metadata = subprocess.run(
            ["cargo", "metadata", "--locked", "--offline", "--format-version", "1",
             "--filter-platform", "aarch64-unknown-linux-gnu"],
            cwd=repo,
            capture_output=True,
            text=True,
        )
        if metadata.returncode and "failed to download" in metadata.stderr and not os.getenv("GITHUB_ACTIONS"):
            self.skipTest("a target-specific Cargo package is missing from the local offline cache")
        self.assertEqual(metadata.returncode, 0, metadata.stderr)

        with tempfile.TemporaryDirectory(prefix="retrotree-package-validation-") as temporary:
            root = Path(temporary)
            analyzer = root / "retrotree-arm64-fixture"
            manager = root / "manager-arm64-fixture"
            abi_report = root / "ABI-report.txt"
            output = root / "distribution"
            output.mkdir()
            elf = bytearray(64)
            elf[:6] = b"\x7fELF\x02\x01"
            elf[18:20] = (183).to_bytes(2, "little")
            analyzer.write_bytes(elf)
            manager.write_bytes(elf)
            abi_report.write_text("Temporary packager integration fixture\n", encoding="utf-8")
            subprocess.run(
                [
                    sys.executable,
                    str(repo / "scripts" / "package-manager.py"),
                    "--analyzer", str(analyzer),
                    "--manager", str(manager),
                    "--abi-report", str(abi_report),
                    "--output", str(output),
                ],
                cwd=repo,
                check=True,
                env=os.environ.copy(),
            )

            analyzer_version = MODULE.cargo_version(repo / "Cargo.toml")
            manager_version = MODULE.cargo_version(repo / "manager" / "Cargo.toml")
            package = output / f"retrotree-v{analyzer_version}-rocknix-arm64.tar.gz"
            MODULE.validate_analyzer_package(package, analyzer_version)
            MODULE.validate_manager_archives(
                output / f"retrotree-manager-v{manager_version}-rocknix-arm64-offline.zip",
                output / f"retrotree-manager-v{manager_version}-rocknix-arm64-online.zip",
                manager_version,
                package,
            )
            MODULE.validate_distribution_checksums(output)


if __name__ == "__main__":
    unittest.main()
