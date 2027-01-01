"""Release gates use fixtures only, without creating tags or touching GitHub."""

from pathlib import Path
import plistlib
import tempfile
import unittest

import dist

SHA = "1" * 64


class ReleaseTests(unittest.TestCase):
    def test_release_and_preview_refs(self):
        for version in ["0.1.0", "1.2.3-rc.2", "10.20.3-dev-1.0"]:
            tag = "v" + version
            self.assertEqual(dist.validate(f"refs/tags/{tag}", SHA, SHA, version), tag)
        self.assertIsNone(dist.validate("refs/heads/main", SHA[:40], SHA[:40], "0.1.0"))

    def test_invalid_tag_version_and_checkout(self):
        for version in ["0.1", "1.2.03", "1.2.3-01", "1.2.3-", "1.2.3+build", "1.2.3-rc..2"]:
            with self.assertRaises(ValueError):
                dist.validate("refs/tags/v" + version, SHA, SHA, version)
        for ref in ["refs/tags/v0.2.0", "refs/tags/0.1.0", "refs/pull/1/merge"]:
            with self.assertRaises(ValueError):
                dist.validate(ref, SHA, SHA, "0.1.0")
        with self.assertRaises(ValueError):
            dist.validate("refs/tags/v0.1.0", SHA, "0" * 64, "0.1.0")

    def fixture(self, root, platform, include_bluetooth=True):
        package = root / dist.archive_name(platform)
        with tempfile.TemporaryDirectory() as tmp:
            binary, docs = dist.layout(platform)
            binary = Path(tmp) / binary
            docs = Path(tmp) / docs
            binary.parent.mkdir(parents=True, exist_ok=True)
            binary.write_bytes(b"fixture")
            binary.chmod(0o755)
            docs.mkdir(parents=True, exist_ok=True)
            for name in ["LICENSE", "README.md", "THIRD_PARTY_NOTICES.txt"]:
                (docs / name).write_text("fixture")
            (docs / "VERSION.txt").write_bytes(dist.manifest(platform, SHA))
            if platform == "macos-aarch64":
                info = {"CFBundleExecutable": "perto"}
                if include_bluetooth:
                    info["NSBluetoothAlwaysUsageDescription"] = "Observe nearby signals"
                (docs.parent / "Info.plist").write_bytes(plistlib.dumps(info))
            dist.pack(Path(tmp), package)
        (root / (package.name + ".sha256")).write_bytes(
            f"{dist.digest(package)}  {package.name}\n".encode())
        return package

    def test_bundle_without_bluetooth_purpose_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            archive = self.fixture(Path(tmp), "macos-aarch64", include_bluetooth=False)
            with self.assertRaisesRegex(ValueError, "CoreBluetooth"):
                dist.verify(archive, "macos-aarch64", SHA)

    def test_missing_wrong_commit_extra_corrupt_and_complete_set(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for platform in dist.TARGETS:
                with self.assertRaises(ValueError):
                    dist.aggregate(root, SHA)
                last = self.fixture(root, platform)
            with self.assertRaises(ValueError):
                dist.aggregate(root, "2" * 64)
            dist.aggregate(root, SHA)
            self.assertEqual(len((root / "SHA256SUMS").read_text().splitlines()), 3)
            with self.assertRaises(ValueError):
                dist.aggregate(root, SHA)
            (root / "SHA256SUMS").unlink()
            last.write_bytes(b"tampered")
            with self.assertRaisesRegex(ValueError, "Checksum"):
                dist.aggregate(root, SHA)
