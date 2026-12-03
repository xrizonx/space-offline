"""Synthetic bundle provenance tests."""
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("bundle_validation", Path(__file__).with_name("bundle_validation.py"))
bv = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(bv)


class BundleTests(unittest.TestCase):
    def test_paths_and_duplicates(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "invented.tsv").write_bytes(b"abc")
            row = ("invented.tsv", 1, "a" * 64, [])
            bv.verify_paths(root, [row])
            with self.assertRaises(ValueError):
                bv.verify_paths(root, [row, row])
            for bad in ("../outside", "C:/outside", "/outside", "x/../invented.tsv", "x\\y"):
                with self.subTest(bad=bad), self.assertRaises(ValueError):
                    bv.safe_file(root, bad)

    def test_changed_authored_input(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "input.tsv").write_bytes(b"abc")
            inputs = {"input.tsv": hashlib.sha256(b"abc").hexdigest()}
            bv.verify_inputs(root, inputs)
            (root / "input.tsv").write_bytes(b"def")
            with self.assertRaises(ValueError):
                bv.verify_inputs(root, inputs)

    def test_selected_client_resource_provenance(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            client = root / "tq-offline"
            client.mkdir()
            cache = root / "ResFiles" / "ab"
            cache.mkdir(parents=True)
            (cache / "fixture").write_bytes(b"abc")
            md5 = hashlib.md5(b"abc", usedforsecurity=False).hexdigest()
            index = client / "resfileindex.txt"
            index.write_text(f"res:/invented,ab/fixture,{md5},3,3\n", encoding="utf-8")
            sources = {"res:/invented": md5}
            bv.verify_sources(root, client, sources)
            index.write_text(f"res:/invented,ab/fixture,{'0' * 32},3,3\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                bv.verify_sources(root, client, sources)


if __name__ == "__main__":
    unittest.main()
