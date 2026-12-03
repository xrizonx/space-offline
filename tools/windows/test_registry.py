"""Invented registry fixtures; never downloads or compiles crates."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("prepare_registry", Path(__file__).with_name("prepare_registry.py"))
registry = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(registry)


class RegistryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.src = self.root / "source"
        self.src.mkdir()
        (self.src / "fixture-1.0").mkdir()
        (self.src / "fixture-1.0/data").write_bytes(b"synthetic")
        (self.src / "unapproved-2.0").mkdir()
        self.dst = self.root / "destination"

    def test_only_approved_crates_staged(self):
        with mock.patch.object(registry, "approved_names", return_value=["fixture-1.0"]):
            with mock.patch.object(registry, "verify") as verify:
                registry.stage(self.src, self.dst)
                verify.assert_called_once()
        self.assertEqual(sorted(p.name for p in self.dst.iterdir()), ["fixture-1.0"])
        self.assertEqual((self.dst / "fixture-1.0/data").read_bytes(), b"synthetic")

    def test_failed_verification_does_not_publish(self):
        with mock.patch.object(registry, "approved_names", return_value=["fixture-1.0"]):
            with mock.patch.object(registry, "verify", side_effect=ValueError("bad digest")):
                with self.assertRaises(ValueError):
                    registry.stage(self.src, self.dst)
        self.assertFalse(self.dst.exists())
        self.assertFalse(list(self.root.glob("destination.staging-*")))

    def test_existing_and_nested_destination_refused(self):
        self.dst.mkdir()
        with self.assertRaises(ValueError):
            registry.stage(self.src, self.dst)
        with self.assertRaises(ValueError):
            registry.stage(self.src, self.src / "nested")

    def test_missing_crate_refused(self):
        with mock.patch.object(registry, "approved_names", return_value=["missing-1.0"]):
            with self.assertRaises(ValueError):
                registry.stage(self.src, self.dst)
        self.assertFalse(self.dst.exists())


if __name__ == "__main__":
    unittest.main()
