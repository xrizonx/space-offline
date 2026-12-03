"""Synthetic PID ownership tests; no Windows APIs invoked."""
import importlib.util
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location("listener", Path(__file__).with_name("listener.py"))
listener = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(listener)


class ListenerTests(unittest.TestCase):
    def test_exact_loopback_owner(self):
        self.assertTrue(listener.matches({"rows": [{"address": "127.0.0.1", "pid": 123}]}, 123))

    def test_reject_wrong_pid_wildcard_and_malformed(self):
        for data in ({}, {"rows": []}, {"rows": [{"address": "127.0.0.1", "pid": 124}]},
                     {"rows": [{"address": "0.0.0.0", "pid": 123}]},
                     {"rows": [{"address": "::", "pid": 123}]},
                     {"rows": [{"address": "127.0.0.1", "pid": "123"}]},
                     {"rows": [{"address": "127.0.0.1", "pid": 123}, {"address": "::", "pid": 123}]}):
            with self.subTest(data=data):
                self.assertFalse(listener.matches(data, 123))


if __name__ == "__main__":
    unittest.main()
