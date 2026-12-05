"""Synthetic tests for inert client contract discovery."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
import zipfile
import zlib

spec = importlib.util.spec_from_file_location("client_contracts", Path(__file__).with_name("client_contracts.py"))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

class ContractTests(unittest.TestCase):
    def test_candidates_only_and_no_writes(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "code.ccp"
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("photo.pyj", zlib.compress(b"GetPaperDollData Pictures/Characters"))
                archive.writestr("overlay.pyj", zlib.compress(b"Carbon.io watermark"))
                archive.writestr("unrelated.pyj", zlib.compress(b"other"))
            old = path.read_bytes()
            count, matches = mod.scan(path)
            self.assertEqual(count, 3)
            self.assertEqual(dict(matches)["photo.pyj"], ["pictures/characters", "getpaperdolldata"])
            self.assertEqual(dict(matches)["overlay.pyj"], ["carbon.io", "watermark"])
            self.assertEqual(path.read_bytes(), old)
            self.assertEqual(list(Path(tmp).iterdir()), [path])

    def test_corrupt_member_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "code.ccp"
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("bad.pyj", b"broken")
            with self.assertRaises(zlib.error):
                mod.scan(path)

if __name__ == "__main__":
    unittest.main()
