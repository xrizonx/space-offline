"""Synthetic packaging gate tests; no real client or build artifacts."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
import zipfile

SPEC = importlib.util.spec_from_file_location("windows_package", Path(__file__).with_name("package.py"))
pack = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(pack)


class PackageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.state = {"revision": "a" * 40, "clean": True}
        entries = []
        for name in pack.REQUIRED:
            path = self.root / name
            path.write_bytes(name.encode("ascii"))
            entries.append(pack.receipt.hash_binary(path))
        self.report = {"schema": 1, "same_clean_revision": True,
                       "source_before": self.state.copy(), "source_after": self.state.copy(),
                       "target": pack.TARGET, "status": "passed_requested_steps",
                       "steps": {step: "passed" for step in pack.STEPS}, "binaries": entries}

    def test_validated_binary_set(self):
        self.assertEqual(pack.validate_report(self.report, self.state, self.root), "a" * 40)

    def test_development_preview_is_not_a_qualified_release(self):
        self.report["build_mode"] = "development-preview"
        self.report["steps"] = {step: "passed" for step in pack.PREVIEW_STEPS}
        self.report["steps"]["workspace_tests"] = "not_requested"
        self.assertEqual(pack.validate_report(self.report, self.state, self.root, True), "a" * 40)
        with self.assertRaises(ValueError):
            pack.validate_report(self.report, self.state, self.root)
        self.report["steps"]["targeted_tests"] = "not_requested"
        with self.assertRaises(ValueError):
            pack.validate_report(self.report, self.state, self.root, True)

    def test_unexecuted_smoke_refused(self):
        self.report["steps"]["controls_smoke"] = "not_requested"
        with self.assertRaises(ValueError):
            pack.validate_report(self.report, self.state, self.root)

    def test_capture_decoder_required_and_hash_verified(self):
        decoder = self.root / "evecap.exe"
        self.assertIn("evecap.exe", pack.REQUIRED)
        self.assertTrue(decoder.is_file())
        decoder.unlink()
        with self.assertRaisesRegex(ValueError, "Missing or linked executable: evecap.exe"):
            pack.validate_report(self.report, self.state, self.root)
        decoder.write_bytes(b"changed decoder")
        with self.assertRaisesRegex(ValueError, "Executable does not match validated receipt: evecap.exe"):
            pack.validate_report(self.report, self.state, self.root)

    def test_changed_binary_refused(self):
        (self.root / pack.REQUIRED[0]).write_bytes(b"changed")
        with self.assertRaises(ValueError):
            pack.validate_report(self.report, self.state, self.root)

    def test_wrong_revision_or_dirty_checkout_refused(self):
        for state in ({"revision": "b" * 40, "clean": True}, {"revision": "a" * 40, "clean": False}):
            with self.assertRaises(ValueError):
                pack.validate_report(self.report, state, self.root)

    def test_archive_with_runtime_data_refused(self):
        path = self.root / "fixture.zip"
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("preview/var/world.dat", "synthetic")
        with zipfile.ZipFile(path) as z:
            with self.assertRaises(ValueError):
                pack.check_archive(z, "preview/")


if __name__ == "__main__":
    unittest.main()
