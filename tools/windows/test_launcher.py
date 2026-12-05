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
    def test_native_launch_block_requires_exact_policy(self):
        block = {"build": 3720952, "server": launcher.HOST, "env": launcher.NATIVE_CLIENT_ENV,
                 "args": launcher.NATIVE_CLIENT_FLAGS,
                 "forbid_args": ["/refreshToken", "/enableTelemetry", "/py", "/tools", "/thinclient"]}
        import json
        with mock.patch.object(launcher, "client_copy", return_value=Path("fixture")), \
                mock.patch.object(launcher, "pinned_build", return_value="3720952"), \
                mock.patch.object(launcher, "native_command", return_value=mock.Mock(stdout=json.dumps(block).encode())) as run, \
                mock.patch.object(launcher.subprocess, "run") as legacy:
            self.assertEqual(launcher.prepare_launch("fixture", native=True), (Path("fixture"), block))
            run.assert_called_once_with("client-launch-verify", launcher.ROOT, Path("fixture"), timeout=320)
            legacy.assert_not_called()
            for changes in ({"server": "example.invalid"}, {"forbid_args": []}, {"args": []}, {"env": {}}):
                with self.assertRaisesRegex(ValueError, "Unexpected native launch contract"):
                    launcher.native_launch_block(json.dumps(dict(block, **changes)).encode())

    def test_native_client_verify_refuses_before_settings(self):
        with mock.patch.object(launcher, "client_copy", return_value=Path("fixture")), \
                mock.patch.object(launcher, "native_command", side_effect=OSError("missing verifier")), \
                mock.patch.object(launcher.subprocess, "run") as legacy:
            with self.assertRaisesRegex(ValueError, "Native client verification"):
                launcher.prepare_launch("fixture", native=True)
            legacy.assert_not_called()

    def test_native_provenance_command_selection(self):
        with mock.patch.object(launcher, "native_command") as command:
            launcher.verify_native_bundle(client=Path("fixture"))
            command.assert_called_once_with("bundle-verify-client", launcher.ROOT, Path("fixture"), binary=None, timeout=180)
        with mock.patch.object(launcher, "native_command") as command:
            launcher.verify_native_bundle(client=Path("fixture"), full=False)
            command.assert_called_once_with("bundle-verify-sources", launcher.ROOT, Path("fixture"), binary=None, timeout=180)
        with self.assertRaises(ValueError):
            launcher.verify_native_bundle(full=False)

    def test_native_bundle_failure_does_not_fall_back(self):
        error = launcher.subprocess.CalledProcessError(2, ["bundle-verify"], stderr=b"Content file integrity mismatch")
        with mock.patch.object(launcher, "native_command", side_effect=error), \
                mock.patch.object(launcher, "verify_bundle") as legacy:
            with self.assertRaisesRegex(ValueError, "integrity mismatch"):
                launcher.verify_native_bundle()
            legacy.assert_not_called()

    def test_native_readiness_does_not_bypass_failed_check(self):
        with mock.patch.object(launcher, "native_command", return_value=mock.Mock()) as run:
            self.assertTrue(launcher.probe_server(123, True, native=True)[0])
            run.assert_called_once_with("server-ready", launcher.ROOT, 123, 1, timeout=37)
        error = launcher.subprocess.CalledProcessError(2, ["server-ready"], stderr=b"Game listener ownership changed during the probe")
        with mock.patch.object(launcher, "native_command", side_effect=error), \
                mock.patch.object(launcher.listener, "owned") as legacy:
            ok, reason = launcher.probe_server(123, native=True)
            self.assertFalse(ok)
            self.assertIn("ownership changed", reason)
            legacy.assert_not_called()
        with mock.patch.object(launcher, "native_command") as run:
            self.assertFalse(launcher.probe_server(0, native=True)[0])
            run.assert_not_called()

    def test_integrated_stop_ack_race_and_retry(self):
        session = mock.Mock()
        child = launcher.SessionChild(session, "server")
        def reject(*_):
            child.stop_sent = False
            child.stop_rejected = True
        session.send.side_effect = reject
        child.request_stop()
        self.assertTrue(child.stop_rejected)
        self.assertFalse(child.stop_sent)
        session.send.side_effect = OSError("closed")
        with self.assertRaises(OSError):
            child.request_stop()
        self.assertFalse(child.stop_sent)
        self.assertTrue(child.stop_rejected)

    def test_session_shutdown_order_and_native_mismatch(self):
        import itertools
        for state in itertools.product((False, True), repeat=6):
            client, bots, bots_stopping, server, server_stopping, portrait = state
            expected = ("close-client" if client else
                        ("wait-bots" if bots_stopping else "stop-bots") if bots else
                        ("wait-server" if server_stopping else "stop-server") if server else
                        "stop-portraits" if portrait else "done")
            self.assertEqual(launcher.shutdown_plan(state), expected)
            with mock.patch.object(launcher, "native_command", return_value=mock.Mock(stdout=(expected + "\n").encode())):
                self.assertEqual(launcher.shutdown_plan(state, native=True), expected)
        state = (True, True, False, True, False, True)
        with mock.patch.object(launcher, "native_command", return_value=mock.Mock(stdout=b"stop-server\n")):
            with self.assertRaisesRegex(ValueError, "disagrees"):
                launcher.shutdown_plan(state, native=True)
        with self.assertRaises(ValueError):
            launcher.shutdown_plan((False,) * 5)
        with self.assertRaises(ValueError):
            launcher.shutdown_plan((0,) * 6)

    def test_interrupted_preparation_blocks_startup(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            bundle = root / "content"
            bundle.mkdir()
            (bundle / "MANIFEST.tsv").touch()
            (root / "content-preparation.pending").touch()
            with mock.patch.object(launcher, "BUNDLE", bundle):
                with self.assertRaisesRegex(ValueError, "interrupted"):
                    launcher.require_manifest()
                self.assertEqual(launcher.require_manifest(allow_preparing=True),
                                 bundle / "MANIFEST.tsv")

    def test_missing_manifest_has_first_run_guidance(self):
        with tempfile.TemporaryDirectory() as tmp:
            with mock.patch.object(launcher, "BUNDLE", Path(tmp)):
                with self.assertRaisesRegex(ValueError, "Prepare content"):
                    launcher.verify_bundle()
                with self.assertRaisesRegex(ValueError, "Prepare content"):
                    launcher.verify_bundle_sources(Path("fixture"))
                manifest = Path(tmp) / "MANIFEST.tsv"
                manifest.touch()
                self.assertEqual(launcher.require_manifest(), manifest)

    def test_prepare_command_requires_operator_confirmation_and_client(self):
        for path, confirmed in (("fixture", False), ("", True)):
            with self.subTest(path=path, confirmed=confirmed):
                with mock.patch.object(launcher, "client_copy") as copy:
                    with self.assertRaises(ValueError):
                        launcher.content_prepare_command(path, confirmed)
                    copy.assert_not_called()
        with mock.patch.object(launcher, "client_copy", return_value=Path("example path/tq-offline")):
            command = launcher.content_prepare_command("example path/tq-offline", True)
        self.assertEqual(command[-3:], ["--client", str(Path("example path/tq-offline")), "--confirm-closed"])
        self.assertIn("prepare_content.py", command[2])

    def test_prepare_ignores_host_network_before_extraction(self):
        with tempfile.TemporaryDirectory() as temp:
            with mock.patch.object(launcher, "ROOT", Path(temp)), \
                    mock.patch.object(launcher, "content_prepare_command", return_value=["fixture"]), \
                    mock.patch.object(launcher.isolation, "check", side_effect=AssertionError("network inventory")) as check, \
                    mock.patch.object(launcher, "reachable", return_value=False), \
                    mock.patch.object(launcher, "require_manifest"), \
                    mock.patch.object(launcher.subprocess, "run", return_value=mock.Mock(returncode=0)) as run:
                launcher.prepare_local_content("fixture", True)
                check.assert_not_called()
                run.assert_called_once()

    def test_credentials(self):
        self.assertEqual(launcher.login_token("Test Pilot", "example123"),
                         "Test Pilot:example123")
        for name, pw in [("ab", "example123"), (" Test", "example123"),
                         ("Test Pilot", "bad=pass123"), ("Test Pilot", "has space"),
                         ("Test Pilot", "offline"), ("Test Pilot", "test pilot")]:
            with self.subTest(name=name, pw=pw), self.assertRaises(ValueError):
                launcher.login_token(name, pw)

    def test_cooperative_stop_legacy_and_native(self):
        with tempfile.TemporaryDirectory() as tmp:
            marker = Path(tmp) / "test.stop"
            launcher.cooperative_stop(object(), marker)
            self.assertTrue(marker.is_file())
            with self.assertRaises(FileExistsError):
                launcher.cooperative_stop(object(), marker)
            native = launcher.NativeChild.__new__(launcher.NativeChild)
            with mock.patch.object(native, "request_stop") as stop:
                launcher.cooperative_stop(native, marker)
                stop.assert_called_once()

    def test_server_local_and_signup_off(self):
        args = launcher.server_args(Path("test.stop"), False)
        self.assertEqual(args[args.index("--bind") + 1], "127.0.0.1:26000,signup=off")
        self.assertEqual(args[args.index("--gateway-addr") + 1], "127.0.0.1")
        self.assertEqual(args[args.index("--stop-file") + 1], "test.stop")
        self.assertIn("--world-accounts", args)

    def test_dev_world_and_private_control_are_explicit(self):
        control = Path("private")
        args = launcher.server_args(Path("marker"), False, True, control)
        self.assertEqual(args[args.index("--world") + 1], str(launcher.DEV_WORLD))
        self.assertEqual(args[args.index("--admin") + 1], "127.0.0.1:8090")
        self.assertIn("--dev", args)
        self.assertNotIn("--dev", launcher.server_args(Path("marker"), False))
        self.assertNotIn("--bot-control", launcher.server_args(Path("marker"), False))
        with self.assertRaises(ValueError):
            launcher.server_args(Path("marker"), False, True)
        bot = launcher.bot_args(control, Path("worker.stop"))
        self.assertEqual(bot[bot.index("--connect") + 1], "127.0.0.1:26000")
        self.assertEqual(bot[bot.index("--stop-file") + 1], "worker.stop")

    def test_closed_production_worker(self):
        worker = launcher.bot_args(Path("private"), Path("marker"), False)
        self.assertIn("--closed", worker)
        self.assertNotIn("--bootstrap", worker)
        self.assertNotIn("--closed", launcher.bot_args(Path("private"), Path("marker"), True))

    def test_first_admin_flag_only_for_normal_signup(self):
        self.assertIn("--first-local-admin", launcher.server_args(Path("marker"), True, False))
        self.assertNotIn("--first-local-admin", launcher.server_args(Path("marker"), False, False))
        self.assertNotIn("--first-local-admin", launcher.server_args(Path("marker"), True, True, Path("private")))

    def test_production_admin_uses_normal_world_without_dev_flags(self):
        control = Path("private-production")
        args = launcher.server_args(Path("marker"), False, False, control)
        self.assertEqual(args[args.index("--world") + 1], str(launcher.WORLD))
        self.assertEqual(args[args.index("--admin") + 1], "127.0.0.1:8090")
        self.assertEqual(args[args.index("--bot-control") + 1], str(control))
        for flag in ("--dev", "--training-scale", "--time-scale"):
            self.assertNotIn(flag, args)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertNotEqual(launcher.control_directory(root, root, True),
                                launcher.control_directory(root, root, False))
            self.assertIn("-prod-", launcher.control_directory(root, root, False).name)

    def test_settings_only_save_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "settings.json"
            self.assertEqual(launcher.load_settings(file), "")
            launcher.save_settings("example folder", file)
            self.assertEqual(launcher.load_settings(file), "example folder")
            self.assertEqual(launcher.json.loads(file.read_text()),
                             {"schema": 1, "client_folder": "example folder"})
            file.write_text("broken")
            self.assertEqual(launcher.load_settings(file), "")

    def test_portrait_preferences_and_optional_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "portrait.json"
            self.assertEqual(launcher.load_portrait_settings(file), ("", False))
            launcher.save_portrait_settings("portrait folder", True, file)
            self.assertEqual(launcher.load_portrait_settings(file), ("portrait folder", True))
            self.assertEqual(launcher.json.loads(file.read_text()),
                             {"schema": 1, "folder": "portrait folder", "enabled": True})
            with self.assertRaises(ValueError):
                launcher.save_portrait_settings("", True, file)
            file.write_text("broken")
            self.assertEqual(launcher.load_portrait_settings(file), ("", False))
            self.assertEqual(launcher.prepare_portraits("", False), (None, "Portrait service disabled."))
            library, report = launcher.prepare_portraits("", True)
            self.assertIsNone(library)
            self.assertIn("Choose an existing portrait folder", report)
            library, report = launcher.prepare_portraits("missing", True, Path(tmp) / "missing")
            self.assertIsNone(library)
            self.assertIn("unavailable", report)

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

    def test_verified_launch_ignores_host_network_inventory(self):
        with mock.patch.object(launcher, "prepare_launch", return_value=(Path("test"), {})), \
                mock.patch.object(launcher, "verify_bundle_sources"), \
                mock.patch.object(launcher.listener, "owned", return_value=True), \
                mock.patch.object(launcher.isolation, "check", side_effect=AssertionError("network inventory")) as check:
            launcher.verified_launch("test", 123)
            check.assert_not_called()

    def test_verified_launch_refuses_stale_client_resource_index(self):
        with mock.patch.object(launcher, "prepare_launch", return_value=(Path("test"), {})), \
                mock.patch.object(launcher, "verify_bundle_sources", side_effect=ValueError("stale")):
            with mock.patch.object(launcher.isolation, "check") as check:
                with self.assertRaises(ValueError):
                    launcher.verified_launch("test")
                check.assert_not_called()

    def test_verified_launch_refuses_foreign_listener(self):
        with mock.patch.object(launcher, "prepare_launch", return_value=(Path("test"), {})), \
                mock.patch.object(launcher, "verify_bundle_sources"), \
                mock.patch.object(launcher.listener, "owned", return_value=False):
            with mock.patch.object(launcher.isolation, "check") as check:
                with self.assertRaises(ValueError):
                    launcher.verified_launch("test", 123)
                check.assert_not_called()

    def test_verified_launch_timestamps_successful_check(self):
        with mock.patch.object(launcher, "prepare_launch", return_value=(Path("test"), {})), \
                mock.patch.object(launcher, "verify_bundle_sources"):
            with mock.patch.object(launcher.isolation, "check", return_value=True) as check:
                with mock.patch.object(launcher.time, "monotonic", return_value=123.0):
                    self.assertEqual(launcher.verified_launch("test"), (Path("test"), {}, 123.0))
                check.assert_not_called()
        self.assertTrue(launcher.snapshot_fresh(123.0, 125.0))
        self.assertFalse(launcher.snapshot_fresh(123.0, 127.0))
        self.assertFalse(launcher.snapshot_fresh(123.0, 122.0))

    def test_monitor_fails_closed(self):
        for exc in (OSError("query failed"), RuntimeError("listener unavailable")):
            with mock.patch.object(launcher.listener, "owned", side_effect=exc):
                self.assertFalse(launcher.monitor_local_listener(123))
        for owned in (True, False):
            with mock.patch.object(launcher.listener, "owned", return_value=owned) as check:
                self.assertEqual(launcher.monitor_local_listener(123), owned)
                check.assert_called_once_with(launcher.PORT, 123)

    def test_client_args_preserve_spaces(self):
        args = launcher.client_args(Path("test folder"), {"args": ["/noCrashReportUpload"]},
                                    "Test Pilot:example123")
        self.assertEqual(args[1:],
                         ["/server:127.0.0.1", "/ssoToken=Test Pilot:example123",
                          "/noCrashReportUpload"])

    def test_agency_diagnostics_are_opt_in(self):
        diag = Path("private diagnostic folder")
        block = {"args": ["/noCrashReportUpload"]}
        default = launcher.client_args(Path("client"), block, "Test Pilot:example123")
        enabled = launcher.client_args(Path("client"), block, "Test Pilot:example123", diag)
        self.assertEqual(enabled, default + ["/fileLogDirectory=" + str(diag / "client")])
        self.assertEqual(block, {"args": ["/noCrashReportUpload"]})
        normal = launcher.server_args(Path("stop"), False)
        captured = launcher.server_args(Path("stop"), False, diagnostics=diag)
        self.assertNotIn("--capture", normal)
        self.assertEqual(captured, normal + ["--capture", str(diag / "capture")])
        with self.assertRaises(ValueError):
            launcher.client_args(Path("client"), block, "Test Pilot:example123", Path("bad=path"))

    def test_agency_diagnostics_use_separate_fresh_directory(self):
        with tempfile.TemporaryDirectory() as tmp:
            private = Path(tmp)
            with mock.patch.object(launcher, "prepare_control_directory", return_value=private) as prepare:
                self.assertEqual(launcher.prepare_diagnostic_directory(), private)
                self.assertRegex(prepare.call_args.kwargs["diagnostic_id"], r"^[0-9a-f]{32}$")
                self.assertTrue((private / "capture").is_dir())
                self.assertTrue((private / "client").is_dir())
                with self.assertRaises(FileExistsError):
                    launcher.prepare_diagnostic_directory()

    def test_integrated_setup_commands_require_explicit_consent(self):
        with mock.patch.object(launcher, "client_copy", return_value=Path("fixture/tq-offline")):
            for action in ("prepare", "restore"):
                with self.assertRaises(ValueError):
                    launcher.setup_command("fixture", action, True)
                cmd = launcher.setup_command("fixture", action, True, True, True)
                self.assertIn("--confirm-copy-write", cmd)
                self.assertIn("--confirm-cache-write", cmd)
                self.assertIn(action, cmd)
            for action in ("plan", "verify"):
                cmd = launcher.setup_command("fixture", action, True, True, True)
                self.assertNotIn("--confirm-copy-write", cmd)
                self.assertNotIn("--confirm-cache-write", cmd)
            with self.assertRaises(ValueError):
                launcher.setup_command("fixture", "prepare", False, True, True)

    def test_integrated_setup_logs_failure_and_success(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "setup.log"
            with mock.patch.object(launcher, "setup_command", return_value=["fixture"]), \
                    mock.patch.object(launcher.subprocess, "run", return_value=mock.Mock(returncode=1)):
                with self.assertRaisesRegex(ValueError, "setup.log"):
                    launcher.run_setup_action("fixture", "verify", path)
            self.assertTrue(path.is_file())
            with mock.patch.object(launcher, "setup_command", return_value=["fixture"]), \
                    mock.patch.object(launcher.subprocess, "run", return_value=mock.Mock(returncode=0)):
                self.assertEqual(launcher.run_setup_action("fixture", "verify", path.with_name("ok.log")),
                                 path.with_name("ok.log"))

    def test_bounded_log_tail(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "large.log"
            path.write_bytes(b"a" * 100000 + b"latest")
            self.assertEqual(launcher.tail_log(path, 6), "latest")
            self.assertEqual(len(launcher.tail_log(path)), 12000)

    def test_server_preflight_refuses_occupied_ports_and_stale_content(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "eve-offline-server.exe"
            binary.touch()
            with mock.patch.object(launcher, "BIN", Path(tmp)), \
                    mock.patch.object(launcher, "reachable", return_value=True), \
                    mock.patch.object(launcher, "verify_bundle") as verify:
                with self.assertRaisesRegex(ValueError, "occupied"):
                    launcher.server_preflight("fixture")
                verify.assert_not_called()
            with mock.patch.object(launcher, "BIN", Path(tmp)), \
                    mock.patch.object(launcher, "reachable", return_value=False), \
                    mock.patch.object(launcher, "client_copy", return_value=Path("fixture")), \
                    mock.patch.object(launcher, "verify_bundle"), \
                    mock.patch.object(launcher, "verify_bundle_sources", side_effect=ValueError("stale")):
                with self.assertRaisesRegex(ValueError, "stale"):
                    launcher.server_preflight("fixture")


    def test_local_signup_on_keeps_loopback_and_world_accounts(self):
        args = launcher.server_args(Path("fixture.stop"), True)
        self.assertEqual(args[args.index("--bind") + 1], "127.0.0.1:26000,signup=on")
        self.assertIn("--world-accounts", args)

    def test_probe_waits_for_ownership_before_opening_socket(self):
        with mock.patch.object(launcher.listener, "owned", return_value=False), \
                mock.patch.object(launcher.subprocess, "run") as run:
            ok, reason = launcher.probe_server(123)
            self.assertFalse(ok)
            self.assertIn("owned game listener", reason)
            run.assert_not_called()

    def test_probe_preserves_greeting_and_post_probe_ownership_checks(self):
        with mock.patch.object(launcher.listener, "owned", side_effect=[True, False]), \
                mock.patch.object(launcher.subprocess, "run", return_value=mock.Mock(returncode=0)):
            ok, reason = launcher.probe_server(123)
            self.assertFalse(ok)
            self.assertIn("ownership changed", reason)
        with mock.patch.object(launcher.listener, "owned", return_value=True), \
                mock.patch.object(launcher.subprocess, "run", return_value=mock.Mock(returncode=1)):
            self.assertFalse(launcher.probe_server(123)[0])
        with mock.patch.object(launcher.listener, "owned", return_value=True), \
                mock.patch.object(launcher.subprocess, "run", return_value=mock.Mock(returncode=0)):
            self.assertTrue(launcher.probe_server(123)[0])


    def test_dev_control_uses_verified_profile_fallback(self):
        import os
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            script = root / "server/crates/eve-server/src/private_acl.ps1"
            script.parent.mkdir(parents=True)
            script.write_text("exit 0", encoding="utf-8")
            local = root / "Local"
            profile = root / "Profile"
            env = {"LOCALAPPDATA": str(local), "USERPROFILE": str(profile),
                   "SystemRoot": str(root)}
            with mock.patch.dict(os.environ, env, clear=True), \
                    mock.patch.object(launcher.subprocess, "run", side_effect=[
                        mock.Mock(returncode=22), mock.Mock(returncode=0)]) as run:
                selected = launcher.prepare_control_directory(root)
                self.assertEqual(selected.parent, profile)
                self.assertEqual(run.call_count, 2)
            with mock.patch.dict(os.environ, dict(env, SPACE_OFFLINE_CONTROL_ROOT=str(local)), clear=True), \
                    mock.patch.object(launcher.subprocess, "run", return_value=mock.Mock(returncode=22)) as run:
                with self.assertRaisesRegex(ValueError, "reparse ancestor"):
                    launcher.prepare_control_directory(root)
                self.assertEqual(run.call_count, 1)


    def test_starting_server_can_be_stopped_without_readiness(self):
        server = mock.Mock()
        server.poll.return_value = None
        stop = Path("fixture.stop")
        self.assertTrue(launcher.can_stop_server(server, stop, False, False, None, None))
        self.assertFalse(launcher.can_stop_server(server, stop, True, False, None, None))
        self.assertFalse(launcher.can_stop_server(server, stop, False, True, None, None))
        self.assertFalse(launcher.can_stop_server(server, stop, False, False, object(), None))
        self.assertFalse(launcher.can_stop_server(server, stop, False, False, None, object()))
        self.assertFalse(launcher.can_stop_server(server, None, False, False, None, None))
        server.poll.return_value = 0
        self.assertFalse(launcher.can_stop_server(server, stop, False, False, None, None))


if __name__ == "__main__":
    unittest.main()
