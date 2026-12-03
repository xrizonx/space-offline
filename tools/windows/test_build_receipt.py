"""Synthetic build receipt tests."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("build_receipt", Path(__file__).with_name("build_receipt.py"))
receipt = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(receipt)


class ReceiptTests(unittest.TestCase):
    def test_pending_not_requested_and_failure_distinct(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with mock.patch.object(receipt, "source_state", return_value={"revision": "fixture", "clean": True}):
                report = receipt.Receipt(root, root, "fixture", {"build": True, "test": False})
                self.assertEqual(report.data["steps"], {"build": "pending", "test": "not_requested"})
                def fail():
                    raise RuntimeError("fixture failure")
                with self.assertRaises(RuntimeError):
                    report.step("build", fail)
                report.finish(root, False)
                saved = json.loads(report.path.read_text())
                self.assertEqual(saved["status"], "failed")
                self.assertEqual(saved["steps"]["build"], "failed")
                self.assertEqual(saved["steps"]["test"], "not_requested")

    def test_success_and_binary_hash(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with mock.patch.object(receipt, "source_state", return_value={"revision": "fixture", "clean": True}):
                report = receipt.Receipt(root, root, "fixture", {"build": True})
                report.step("build", lambda: None)
                binary = root / "example.exe"
                binary.write_bytes(b"abc")
                report.data["binaries"] = [receipt.hash_binary(binary)]
                report.finish(root, True)
                self.assertEqual(report.data["binaries"][0]["sha256"],
                                 "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
                self.assertTrue(report.data["same_clean_revision"])


if __name__ == "__main__":
    unittest.main()
