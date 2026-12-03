"""Synthetic launcher tests; no client, server, or network is started."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("windows_launcher",
                                              Path(__file__).with_name("launcher.py"))
launcher = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(launcher)


class LauncherTests(unittest.TestCase):
    def test_credentials(self):
        self.assertEqual(launcher.login_token("Test Pilot", "example123"),
                         "Test Pilot:example123")
        for name, pw in [("ab", "example123"), (" Test", "example123"),
                         ("Test Pilot", "bad=pass123"), ("Test Pilot", "has space"),
                         ("Test Pilot", "offline"), ("Test Pilot", "test pilot")]:
            with self.subTest(name=name, pw=pw), self.assertRaises(ValueError):
                launcher.login_token(name, pw)

    def test_server_local_and_signup_off(self):
        args = launcher.server_args(Path("test.stop"), False)
        self.assertEqual(args[args.index("--bind") + 1], "127.0.0.1:26000,signup=off")
        self.assertEqual(args[args.index("--gateway-addr") + 1], "127.0.0.1")
        self.assertEqual(args[args.index("--stop-file") + 1], "test.stop")
        self.assertIn("--world-accounts", args)

    def test_copy_and_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "tools").mkdir()
            (root / "tools/builds.tsv").write_text("1234\tTEST\tpinned\t-\tfixture\n")
            client = root / "tq-offline"
            (client / "bin64").mkdir(parents=True)
            (client / "bin64/exefile.exe").touch()
            (root / "ResFiles").mkdir()
            (client / "start.ini").write_text("build = 1234\n")
            self.assertEqual(launcher.client_copy(client, root), client.resolve())
            (client / "start.ini").write_text("build = 1235\n")
            with self.assertRaises(ValueError):
                launcher.client_copy(client, root)
            with self.assertRaises(ValueError):
                launcher.client_copy(root, root)

    def test_verified_launch_refuses_failed_network_check(self):
        with mock.patch.object(launcher, "prepare_launch", return_value=(Path("test"), {})):
            with mock.patch.object(launcher.isolation, "check", side_effect=launcher.isolation.IsolationError("offline required")):
                with self.assertRaises(launcher.isolation.IsolationError):
                    launcher.verified_launch("test")

    def test_verified_launch_timestamps_successful_check(self):
        with mock.patch.object(launcher, "prepare_launch", return_value=(Path("test"), {})):
            with mock.patch.object(launcher.isolation, "check", return_value=True) as check:
                with mock.patch.object(launcher.time, "monotonic", return_value=123.0):
                    self.assertEqual(launcher.verified_launch("test"), (Path("test"), {}, 123.0))
                check.assert_called_once_with()
        self.assertTrue(launcher.snapshot_fresh(123.0, 125.0))
        self.assertFalse(launcher.snapshot_fresh(123.0, 127.0))
        self.assertFalse(launcher.snapshot_fresh(123.0, 122.0))

    def test_monitor_fails_closed(self):
        for exc in (launcher.isolation.IsolationError("connected"), OSError("query failed")):
            with mock.patch.object(launcher.isolation, "check", side_effect=exc):
                self.assertFalse(launcher.monitor_network())

    def test_client_args_preserve_spaces(self):
        args = launcher.client_args(Path("test folder"), {"args": ["/noCrashReportUpload"]},
                                    "Test Pilot:example123")
        self.assertEqual(args[1:],
                         ["/server:127.0.0.1", "/ssoToken=Test Pilot:example123",
                          "/noCrashReportUpload"])


if __name__ == "__main__":
    unittest.main()
