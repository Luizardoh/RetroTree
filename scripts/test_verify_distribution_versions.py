"""Dependency-free regression tests for package version derivation."""
import importlib.util
from pathlib import Path
import unittest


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
        good = {"version": "1.2.3", "platform": "rocknix", "architecture": "aarch64"}
        MODULE.validate_analyzer_manifest(good, "1.2.3")
        with self.assertRaisesRegex(ValueError, "manifest version"):
            MODULE.validate_analyzer_manifest({**good, "version": "1.2.4"}, "1.2.3")
        with self.assertRaisesRegex(ValueError, "platform or architecture"):
            MODULE.validate_analyzer_manifest({**good, "architecture": "x86_64"}, "1.2.3")

    def test_offline_manager_manifest_checks_analyzer_digest(self):
        MODULE.validate_managed_digest({"sha256": "a" * 64}, "a" * 64)
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            MODULE.validate_managed_digest({"sha256": "b" * 64}, "a" * 64)


if __name__ == "__main__":
    unittest.main()
