"""Synthetic native dependency packaging tests; no client data or network."""
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import subprocess
import sys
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


    def test_worker_uses_distribution_release_not_module_version(self):
        with tempfile.TemporaryDirectory() as temp:
            site = Path(temp)
            for name, version in (("pefile", "2024.8.26"), ("capstone", "5.0.9")):
                metadata = site / (name + "-" + version + ".dist-info")
                metadata.mkdir()
                (metadata / "METADATA").write_text(
                    f"Metadata-Version: 2.1\nName: {name}\nVersion: {version}\n",
                    encoding="utf-8")
            (site / "pefile.py").write_text(
                "__version__ = 'different'\n"
                "class PEFormatError(Exception): pass\n"
                "def PE(**kwargs): raise PEFormatError()\n", encoding="utf-8")
            (site / "capstone.py").write_text(
                "__version__ = '5.0.0'\nCS_ARCH_X86 = 3\nCS_MODE_64 = 8\n"
                "class Instruction:\n mnemonic = 'mov'\n size = 3\n operands = [1, 2]\n"
                "class Cs:\n def __init__(self, *args): pass\n"
                " def disasm(self, *args): return [Instruction()]\n", encoding="utf-8")
            script = site / "fixture_content.py"
            script.write_text("print('fixture extraction invoked')\n", encoding="utf-8")
            command = [sys.executable, "-I", "-S", "-c", deps.WORKER,
                       str(site), str(script), "--fixture"]
            result = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("fixture extraction invoked", result.stdout)
            (site / "capstone-5.0.9.dist-info" / "METADATA").write_text(
                "Metadata-Version: 2.1\nName: capstone\nVersion: 0.0.0\n",
                encoding="utf-8")
            result = subprocess.run(command, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("Unexpected verified wheel metadata", result.stderr)
            self.assertNotIn("fixture extraction invoked", result.stdout)


if __name__ == "__main__":
    unittest.main()
