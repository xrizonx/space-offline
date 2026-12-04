"""Synthetic IPv4/IPv6 isolation inventory tests; no network access."""
import importlib.util
from pathlib import Path
import unittest

SPEC = importlib.util.spec_from_file_location("isolation", Path(__file__).with_name("isolation.py"))
guard = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(guard)


def fixture():
    return {
        "schema": 1,
        "adapters": [{"index": 8, "state": "Disabled"}],
        "interfaces": [
            {"index": 1, "family": "IPv4", "state": "Connected"},
            {"index": 1, "family": "IPv6", "state": "Connected"},
            {"index": 8, "family": "IPv4", "state": "Disconnected"},
            {"index": 8, "family": "IPv6", "state": "Disconnected"},
        ],
        "addresses": [
            {"index": 1, "family": "IPv4", "address": "127.0.0.1"},
            {"index": 1, "family": "IPv6", "address": "::1"},
        ],
        "routes": [
            {"index": 1, "family": "IPv4", "destination": "127.0.0.0/8", "next_hop": "0.0.0.0"},
            {"index": 1, "family": "IPv6", "destination": "::1/128", "next_hop": "::"},
        ],
    }


class GuardTests(unittest.TestCase):
    def test_powershell_encoding(self):
        self.assertEqual(guard.encoded_command('A'), 'QQA=')
        self.assertEqual(guard.encoded_command('ABC'), 'QQBCAEMA')

    def test_disconnected_and_loopback_only(self):
        self.assertTrue(guard.validate(fixture()))
        data = fixture()
        data["adapters"] = []
        data["interfaces"] = data["interfaces"][:2]
        self.assertTrue(guard.validate(data))

    def test_numeric_ipv6_scope_on_disconnected_interface(self):
        data = fixture()
        data["addresses"].append({"index": 8, "family": "IPv6", "address": "fe80::1234%8"})
        data["routes"].append({"index": 8, "family": "IPv6",
                               "destination": "fe80::%8/64", "next_hop": "::"})
        self.assertTrue(guard.validate(data))

    def test_scoped_gateway_and_connected_interface_still_refused(self):
        data = fixture()
        data["routes"].append({"index": 8, "family": "IPv6",
                               "destination": "::/0", "next_hop": "fe80::1%8"})
        with self.assertRaisesRegex(guard.IsolationError, "default or gateway"):
            guard.validate(data)
        data = fixture()
        data["addresses"].append({"index": 8, "family": "IPv6", "address": "fe80::1234%8"})
        data["interfaces"][3]["state"] = "Connected"
        with self.assertRaisesRegex(guard.IsolationError, "non-loopback"):
            guard.validate(data)

    def test_invalid_scopes_are_not_silently_removed(self):
        for addr in ("fe80::1%9", "fe80::1%Ethernet", "fe80::1%8%8",
                     "2001:db8::1%8", "fe80::1%8/64"):
            data = fixture()
            data["addresses"].append({"index": 8, "family": "IPv6", "address": addr})
            with self.subTest(addr=addr), self.assertRaisesRegex(guard.IsolationError, "scope"):
                guard.validate(data)
        data = fixture()
        data["addresses"].append({"index": 8, "family": "IPv4", "address": "192.0.2.1%8"})
        with self.assertRaises(guard.IsolationError):
            guard.validate(data)

    def test_active_adapter_even_without_default_route(self):
        data = fixture()
        data["adapters"][0]["state"] = "Up"
        with self.assertRaises(guard.IsolationError):
            guard.validate(data)

    def test_connected_ipv6_even_if_adapter_is_missing(self):
        data = fixture()
        data["adapters"] = []
        data["interfaces"][3]["state"] = "Connected"
        with self.assertRaises(guard.IsolationError):
            guard.validate(data)

    def test_default_and_gateway_routes(self):
        for fam, dest, hop in [("IPv4", "0.0.0.0/0", "0.0.0.0"),
                               ("IPv6", "::/0", "::"),
                               ("IPv4", "192.0.2.0/24", "192.0.2.1"),
                               ("IPv6", "2001:db8::/32", "fe80::1")]:
            data = fixture()
            data["routes"].append({"index": 8, "family": fam, "destination": dest, "next_hop": hop})
            with self.subTest(fam=fam, dest=dest), self.assertRaises(guard.IsolationError):
                guard.validate(data)

    def test_nonlocal_loopback_route(self):
        data = fixture()
        data["routes"].append({"index": 1, "family": "IPv4", "destination": "192.0.2.0/24",
                               "next_hop": "0.0.0.0"})
        with self.assertRaises(guard.IsolationError):
            guard.validate(data)

    def test_incomplete_or_unknown_fails_closed(self):
        for field in ("adapters", "interfaces", "addresses", "routes", "schema"):
            data = fixture()
            del data[field]
            with self.subTest(field=field), self.assertRaises(guard.IsolationError):
                guard.validate(data)
        data = fixture()
        data["addresses"] = data["addresses"][:1]
        with self.assertRaises(guard.IsolationError):
            guard.validate(data)
        data = fixture()
        data["adapters"][0]["state"] = "Unknown"
        with self.assertRaises(guard.IsolationError):
            guard.validate(data)


if __name__ == "__main__":
    unittest.main()
