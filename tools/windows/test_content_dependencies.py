"""Synthetic native dependency packaging tests; no client data or network."""
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import zipfile

SPEC = importlib.util.spec_from_file_location("content_dependencies", Path(__file__).with_name("content_dependencies.py"))
deps = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(deps)


class DependencyTests(unittest.TestCase):
    def test_missing_and_corrupt_wheels(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with mock.patch.object(deps, "WHEELS", {"fixture.whl": hashlib.sha256(b"good").hexdigest()}):
                with self.assertRaisesRegex(ValueError, "Missing"):
                    deps.verify_wheels(root)
                path = root / "fixture.whl"
                path.write_bytes(b"bad")
                with self.assertRaisesRegex(ValueError, "checksum"):
                    deps.verify_wheels(root)
                path.write_bytes(b"good")
                self.assertEqual(deps.verify_wheels(root), [path])

    def test_unpack_safe_wheel(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            wheel = root / "fixture.whl"
            out = root / "site"
            out.mkdir()
            with zipfile.ZipFile(wheel, "w") as archive:
                archive.writestr("fixture/__init__.py", b"data")
            deps.unpack_wheel(wheel, out)
            self.assertEqual((out / "fixture/__init__.py").read_bytes(), b"data")

    def test_unsafe_wheel_members_refused(self):
        for name in ("../escape.py", "/absolute.py", "C:/escape.py", "foo\\bar.py"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                wheel = root / "fixture.whl"
                out = root / "site"
                out.mkdir()
                with zipfile.ZipFile(wheel, "w") as archive:
                    # ZipInfo normalizes Windows separators on construction.
                    # Write a legal placeholder and patch both ZIP header names
                    # with equal-length bytes to exercise the actual malformed input.
                    archive.writestr(name.replace("\\", "/"), b"data")
                if "\\" in name:
                    original = name.replace("\\", "/").encode("ascii")
                    malformed = name.encode("ascii")
                    raw = wheel.read_bytes()
                    self.assertEqual(raw.count(original), 2)
                    wheel.write_bytes(raw.replace(original, malformed))
                with zipfile.ZipFile(wheel) as archive:
                    self.assertEqual(archive.infolist()[0].orig_filename, name)
                with self.assertRaisesRegex(ValueError, "Unsafe"):
                    deps.unpack_wheel(wheel, out)


if __name__ == "__main__":
    unittest.main()
