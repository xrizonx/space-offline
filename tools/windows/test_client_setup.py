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
    def test_native_maintenance_restore_keeps_legacy_preferences_and_cache(self):
        client = Path("fixture/tq-offline")
        with mock.patch.object(setup, "preflight", return_value=client), \
                mock.patch.object(setup, "verify_writable_copy") as writable, \
                mock.patch.object(setup, "native_maintenance") as native, \
                mock.patch.object(setup.subprocess, "run") as legacy, \
                mock.patch.object(setup.cachefolder, "restore") as cache:
            setup.run_action(str(client), "restore", True, True, True, native=True)
            writable.assert_called_once_with(client)
            self.assertEqual(native.call_args_list, [
                mock.call(client, "client-maintenance-plan"),
                mock.call(client, "client-restore-files", "confirm-closed-and-copy-write"),
            ])
            self.assertEqual(legacy.call_args.args[0][3], "revert")
            cache.assert_called_once_with(client, True)
            native.reset_mock()
            legacy.reset_mock()
            cache.reset_mock()
            native.side_effect = ValueError("unknown client state")
            with self.assertRaisesRegex(ValueError, "unknown client"):
                setup.run_action(str(client), "restore", True, True, True, native=True)
            legacy.assert_not_called()
            cache.assert_not_called()

    def test_native_verify_uses_read_only_native_gates(self):
        client = Path("fixture/tq-offline")
        with mock.patch.object(setup, "preflight", return_value=client), \
                mock.patch.object(setup, "inspect_start_ini"), \
                mock.patch.object(setup.launcher, "prepare_launch") as launch, \
                mock.patch.object(setup.launcher, "verify_native_bundle") as bundle, \
                mock.patch.object(setup.launcher, "content_prepare_command", return_value=["content"]) as content, \
                mock.patch.object(setup.subprocess, "run") as legacy:
            setup.run_action(str(client), "verify", True, native=True)
            launch.assert_called_once_with(str(client), native=True)
            bundle.assert_called_once_with(client=client)
            content.assert_called_once_with(str(client), True)
            self.assertEqual(legacy.call_args.args[0], ["content", "--check-only"])

    def test_native_prepare_gates_before_and_after_mutation_and_publication(self):
        client = Path("fixture/tq-offline")
        calls = []
        with mock.patch.object(setup, "preflight", return_value=client), \
                mock.patch.object(setup, "verify_writable_copy"), \
                mock.patch.object(setup, "inspect_start_ini"), \
                mock.patch.object(setup, "native_maintenance", side_effect=lambda p, cmd: calls.append(cmd)) as native, \
                mock.patch.object(setup.cachefolder, "configure", side_effect=lambda *a: calls.append("cache")), \
                mock.patch.object(setup.launcher, "content_prepare_command", return_value=["content"]), \
                mock.patch.object(setup.launcher, "verify_native_bundle", side_effect=lambda **kw: calls.append("bundle")), \
                mock.patch.object(setup.subprocess, "run", side_effect=lambda cmd, **kw: calls.append(cmd[3] if len(cmd)>3 else cmd[0])) as run:
            setup.run_action(str(client), "prepare", True, True, True, native=True)
            apply = next(c.args[0] for c in run.call_args_list if len(c.args[0]) > 3 and c.args[0][3] == "apply")
            self.assertIn("--native-prefs", apply)
            self.assertEqual(calls, ["client-maintenance-plan", "client-settings-plan", "--probe",
                                     "plan", "cache", "apply", "client-settings-verify", "content", "bundle"])
            calls.clear()
            def refuse_plan(p, cmd):
                calls.append(cmd)
                if cmd == "client-settings-plan":
                    raise ValueError("preflight refusal")
            native.side_effect = refuse_plan
            with self.assertRaisesRegex(ValueError, "preflight refusal"):
                setup.run_action(str(client), "prepare", True, True, True, native=True)
            self.assertEqual(calls, ["client-maintenance-plan", "client-settings-plan"])
            calls.clear()
            def refuse_verify(p, cmd):
                calls.append(cmd)
                if cmd == "client-settings-verify":
                    raise ValueError("settings verification refusal")
            native.side_effect = refuse_verify
            with self.assertRaisesRegex(ValueError, "settings verification refusal"):
                setup.run_action(str(client), "prepare", True, True, True, native=True)
            self.assertEqual(calls[-1], "client-settings-verify")
            self.assertNotIn("content", calls)
            self.assertNotIn("bundle", calls)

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

    def test_exact_and_case_duplicates_follow_upstream_windows_order(self):
        import warnings
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, dest = root / "code.ccp", root / "fresh"
            dest.mkdir()
            with warnings.catch_warnings():
                warnings.simplefilter("ignore", UserWarning)
                with zipfile.ZipFile(source, "w") as archive:
                    for name, data in (("A.pyj", b"first"), ("A.pyj", b"second"),
                                       ("a.pyj", b"third"), ("A.pyj", b"last"),
                                       ("folder/B.pyj", b"other")):
                        archive.writestr(name, zlib.compress(data))
            messages = []
            self.assertEqual(bytecode.unpack_archive(source, dest, messages.append), 2)
            self.assertEqual((dest / "A.pyc").read_bytes(), b"last")
            self.assertEqual((dest / "folder/B.pyc").read_bytes(), b"other")
            self.assertEqual(len(list(dest.rglob("*.pyc"))), 2)
            self.assertTrue(any("3 shadowed duplicates" in msg for msg in messages))

    def test_case_alias_final_entry_wins(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, dest = root / "code.ccp", root / "fresh"
            dest.mkdir()
            with zipfile.ZipFile(source, "w") as archive:
                archive.writestr("A.pyj", zlib.compress(b"first"))
                archive.writestr("a.pyj", zlib.compress(b"last"))
            self.assertEqual(bytecode.unpack_archive(source, dest), 1)
            self.assertEqual((dest / "a.pyc").read_bytes(), b"last")

    def test_invalid_stream_refused(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, dest = root / "code.ccp", root / "fresh"
            dest.mkdir()
            with zipfile.ZipFile(source, "w") as archive:
                archive.writestr("bad.pyj", b"invalid")
            with self.assertRaisesRegex(ValueError, "bad.pyj"):
                bytecode.unpack_archive(source, dest)

    def test_shadowed_link_is_refused_with_member_name(self):
        import stat
        import warnings
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source, dest = root / "code.ccp", root / "fresh"
            dest.mkdir()
            with warnings.catch_warnings():
                warnings.simplefilter("ignore", UserWarning)
                with zipfile.ZipFile(source, "w") as archive:
                    link = zipfile.ZipInfo("linked.pyj")
                    link.create_system = 3
                    link.external_attr = (stat.S_IFLNK | 0o777) << 16
                    archive.writestr(link, b"outside")
                    archive.writestr("linked.pyj", zlib.compress(b"regular"))
            with self.assertRaisesRegex(ValueError, "Linked.*linked.pyj"):
                bytecode.unpack_archive(source, dest)
            self.assertFalse(list(dest.iterdir()))

    def test_casefold_file_directory_collision_refused(self):
        for names in (("dir.pyj", "DIR.pyc/file.pyj"),
                      ("DIR.pyc/file.pyj", "dir.pyj")):
            with tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                source, dest = root / "code.ccp", root / "fresh"
                dest.mkdir()
                with zipfile.ZipFile(source, "w") as archive:
                    for name in names:
                        archive.writestr(name, zlib.compress(b"fixture"))
                with self.assertRaisesRegex(ValueError, "file/directory collision"):
                    bytecode.unpack_archive(source, dest)
                self.assertFalse(list(dest.iterdir()))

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

    def test_start_ini_exact_hashes_not_build_number_only(self):
        import hashlib
        import json
        stock = b"[main]\nbuild=1234\ncryptoPack=CryptoAPI\n"
        prepared = b"[main]\nbuild=1234\ncryptoPack = Placebo\n"
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            client = root / "tq-offline"
            client.mkdir()
            patches = root / "tools/patches"
            patches.mkdir(parents=True)
            entry = {"kind": "ini", "sha256_stock": hashlib.sha256(stock).hexdigest(),
                     "sha256_patched": hashlib.sha256(prepared).hexdigest(),
                     "set": {"main.cryptoPack": "Placebo"}}
            (patches / "1234.json").write_text(json.dumps({"files": {"start.ini": entry}}),
                                              encoding="utf-8")
            path = client / "start.ini"
            with mock.patch.object(setup.launcher, "ROOT", root), \
                    mock.patch.object(setup.launcher, "pinned_build", return_value="1234"):
                path.write_bytes(stock)
                self.assertEqual(setup.inspect_start_ini(client), "stock")
                with self.assertRaisesRegex(ValueError, "expected prepared hash"):
                    setup.inspect_start_ini(client, prepared=True)
                path.write_bytes(prepared)
                self.assertEqual(setup.inspect_start_ini(client, prepared=True), "prepared")
                path.write_bytes(stock + b"unknown=1\n")
                with self.assertRaisesRegex(ValueError, "neither the pinned"):
                    setup.inspect_start_ini(client)
                self.assertEqual(path.read_bytes(), stock + b"unknown=1\n")

    def test_preflight_ignores_host_network_inventory(self):
        with tempfile.TemporaryDirectory() as temp:
            client = Path(temp) / "tq-offline"
            client.mkdir()
            for name in ("code.ccp", "resfileindex.txt"):
                (client / name).touch()
            for state in ("connected WAN", "connected LAN", "no loopback", "inventory unavailable"):
                with self.subTest(state=state), \
                        mock.patch.object(setup.launcher, "client_copy", return_value=client), \
                        mock.patch.object(setup.launcher, "reachable", return_value=False), \
                        mock.patch.object(setup.launcher.isolation, "check",
                                          side_effect=setup.launcher.isolation.IsolationError(state)) as check:
                    self.assertEqual(setup.preflight(str(client), True), client)
                    check.assert_not_called()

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
                mock.patch.object(setup, "inspect_start_ini"), \
                mock.patch.object(setup.cachefolder, "configure"), \
                mock.patch.object(setup.launcher.isolation, "check", side_effect=AssertionError("network inventory must not run")) as network_check, \
                mock.patch.object(setup.launcher, "content_prepare_command", return_value=["content"]), \
                mock.patch.object(setup.subprocess, "run") as run:
            setup.run_action(str(client), "prepare", True, True)
            self.assertEqual([c.args[0][3] for c in run.call_args_list[:3]],
                             ["--probe", "plan", "apply"])
            self.assertEqual(run.call_args_list[3].args[0], ["content"])
            run.reset_mock()
            run.side_effect = setup.subprocess.CalledProcessError(2, "fixture")
            with self.assertRaises(setup.subprocess.CalledProcessError):
                setup.run_action(str(client), "prepare", True, True)
            self.assertEqual(run.call_count, 1)
            network_check.assert_not_called()


    def test_native_cache_configuration_and_restore(self):
        cache = setup.cachefolder
        class Registry:
            REG_SZ = 1
            REG_EXPAND_SZ = 2
            KEY_QUERY_VALUE = 1
            KEY_SET_VALUE = 2
            HKEY_CURRENT_USER = 0

            def __init__(self, prior):
                self.value = prior
                self.writes = 0

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

            def OpenKey(self, *args):
                return self

            CreateKeyEx = OpenKey

            def QueryValueEx(self, *args):
                if self.value is None:
                    raise FileNotFoundError
                return self.value

            def SetValueEx(self, key, name, reserved, kind, value):
                self.value = (value, kind)
                self.writes += 1

            def DeleteValue(self, *args):
                self.value = None
                self.writes += 1

        for prior in (None, ("previous cache", 1), ("previous expandable", 2)):
            with self.subTest(prior=prior), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp).resolve()
                client = root / "tq-offline"
                client.mkdir()
                (root / "ResFiles").mkdir()
                reg = Registry(prior)
                # ExpandEnvironmentStrings is only called for expandable values.
                reg.ExpandEnvironmentStrings = lambda value: value
                receipt = client / cache.RECEIPT
                with self.assertRaisesRegex(ValueError, "Approve"):
                    cache.configure(client, False, reg)
                self.assertEqual(reg.value, prior)
                self.assertFalse(receipt.exists())
                cache.configure(client, True, reg)
                self.assertTrue(cache.check(client, reg)[0])
                self.assertTrue(receipt.exists())
                original = receipt.read_bytes()
                cache.configure(client, True, reg)
                self.assertEqual(reg.writes, 1)
                self.assertEqual(receipt.read_bytes(), original)
                reg.value = ("later change", 1)
                cache.restore(client, True, reg)
                self.assertEqual(reg.value, ("later change", 1))
                self.assertTrue(receipt.exists())
                reg.value = (str(root), 1)
                cache.restore(client, False, reg)
                self.assertTrue(receipt.exists())
                cache.restore(client, True, reg)
                self.assertEqual(reg.value, prior)
                self.assertFalse(receipt.exists())


if __name__ == "__main__":
    unittest.main()
