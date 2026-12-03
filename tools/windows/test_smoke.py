"""Synthetic tests for the smoke runner; no compiled server is needed."""
import importlib.util
from pathlib import Path
import subprocess
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("windows_smoke", Path(__file__).with_name("smoke.py"))
smoke = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(smoke)


class SmokeTests(unittest.TestCase):
    def test_loopback_only(self):
        self.assertRegex(smoke.local_address(), r"^127\.0\.0\.1:\d+$")

    def test_probe_checks_exit_code(self):
        with mock.patch.object(smoke.subprocess, "run") as run:
            run.return_value.returncode = 0
            self.assertTrue(smoke.probe(Path("test.exe"), "127.0.0.1:12345"))
            run.return_value.returncode = 1
            self.assertFalse(smoke.probe(Path("test.exe"), "127.0.0.1:12345"))
            run.side_effect = subprocess.TimeoutExpired("test", 4)
            self.assertFalse(smoke.probe(Path("test.exe"), "127.0.0.1:12345"))

    def test_dead_process_is_not_ready(self):
        process = mock.Mock()
        process.poll.return_value = 2
        with mock.patch.object(smoke, "probe") as probe:
            with self.assertRaisesRegex(RuntimeError, "exited during startup"):
                smoke.wait_ready(process, Path("test.exe"), "127.0.0.1:12345", 5)
            probe.assert_not_called()

    def test_greeting_requires_process_still_running(self):
        process = mock.Mock()
        process.poll.side_effect = [None, None]
        with mock.patch.object(smoke, "probe", return_value=True):
            smoke.wait_ready(process, Path("test.exe"), "127.0.0.1:12345", 5)


if __name__ == "__main__":
    unittest.main()
