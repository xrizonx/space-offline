"""Synthetic archive and setup command tests; no real client or server."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import zipfile
import zlib

def load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + ".py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

bytecode = load("prepare_bytecode")
setup = load("client_setup")


class ClientSetupTests(unittest.TestCase):
    def test_unpack_inert_local_data(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, dest = root / "code.ccp", root / "fresh"
            dest.mkdir()
            with zipfile.ZipFile(source, "w") as archive:
                archive.writestr("fixture/example.pyj", zlib.compress(b"synthetic"))
                archive.writestr("ignored.txt", b"ignore")
            self.assertEqual(bytecode.unpack_archive(source, dest), 1)
            self.assertEqual((dest / "fixture/example.pyc").read_bytes(), b"synthetic")

    def test_archive_traversal_and_windows_aliases_refused(self):
        for name in ("../escape.pyj", "C:/escape.pyj", "foo\\bar.pyj",
                     "CON.pyj", "name./x.pyj", "a//b.pyj"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                bytecode.member_path(name)

    def test_duplicate_case_and_invalid_stream_refused(self):
        for items in (("A.pyj", "a.pyj"), ("bad.pyj",)):
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                source, dest = root / "code.ccp", root / "fresh"
                dest.mkdir()
                with zipfile.ZipFile(source, "w") as archive:
                    for name in items:
                        archive.writestr(name, b"invalid" if name == "bad.pyj" else zlib.compress(b"fixture"))
                with self.assertRaises((ValueError, zlib.error)):
                    bytecode.unpack_archive(source, dest)

    def test_truncated_zlib_is_reported_as_value_error(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, dest = root / "code.ccp", root / "fresh"
            dest.mkdir()
            with zipfile.ZipFile(source, "w") as archive:
                archive.writestr("bad.pyj", zlib.compress(b"fixture")[:-2])
            with self.assertRaisesRegex(ValueError, "bad.pyc"):
                bytecode.unpack_archive(source, dest)

    def test_hard_linked_writable_file_is_refused(self):
        import os
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            original = root / "original"
            original.write_bytes(b"fixture")
            alias = root / "alias"
            os.link(original, alias)
            with self.assertRaisesRegex(ValueError, "Hard-linked"):
                setup.launcher.refuse_linked_path(alias, single_link=True)

    def test_write_requires_explicit_confirmation(self):
        for action in ("prepare", "restore"):
            with mock.patch.object(setup, "preflight") as pre:
                with self.assertRaises(ValueError):
                    setup.run_action("fixture", action, True)
                pre.assert_not_called()

    def test_prepare_sequence_and_failure_stops(self):
        client = Path("fixture path/tq-offline")
        with mock.patch.object(setup, "preflight", return_value=client), \
                mock.patch.object(setup, "verify_writable_copy"), \
                mock.patch.object(setup.launcher.isolation, "check"), \
                mock.patch.object(setup.launcher, "content_prepare_command", return_value=["content"]), \
                mock.patch.object(setup.subprocess, "run") as run:
            setup.run_action(str(client), "prepare", True, True)
            self.assertEqual([c.args[0][3] for c in run.call_args_list[:3]],
                             ["plan", "apply", "verify"])
            self.assertEqual(run.call_args_list[3].args[0], ["content"])
            run.reset_mock()
            run.side_effect = setup.subprocess.CalledProcessError(2, "fixture")
            with self.assertRaises(setup.subprocess.CalledProcessError):
                setup.run_action(str(client), "prepare", True, True)
            self.assertEqual(run.call_count, 1)


if __name__ == "__main__":
    unittest.main()
