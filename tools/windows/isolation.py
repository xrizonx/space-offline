#!/usr/bin/env python3
"""Conservative disconnected-host preflight; NOT a Windows network jail."""
import argparse
import base64
import ipaddress
import json
import os
import re
from pathlib import Path
import subprocess
import sys

SCRIPT = Path(__file__).with_name("network_inventory.ps1")
FAMILIES = {"IPv4": 4, "IPv6": 6}
INACTIVE = {"disabled", "disconnected", "not present", "notpresent"}


class IsolationError(RuntimeError):
    """A missing or unsafe network inventory; never authorize launch."""


def encoded_command(script):
    return base64.b64encode(script.encode("utf-16-le")).decode("ascii")


def inventory():
    if os.name != "nt":
        raise IsolationError("Windows network inventory requires Windows.")
    root = Path(os.environ.get("SystemRoot", ""))
    if not root.is_absolute():
        raise IsolationError("Windows SystemRoot unavailable.")
    shell = root / "System32/WindowsPowerShell/v1.0/powershell.exe"
    try:
        result = subprocess.run(
            [str(shell), "-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand",
             encoded_command(SCRIPT.read_text(encoding="utf-8"))],
            stdin=subprocess.DEVNULL, capture_output=True, timeout=15,
            text=True, encoding="ascii", errors="strict",
            creationflags=subprocess.CREATE_NO_WINDOW, check=False)
        if result.returncode != 0 or result.stderr.strip():
            raise IsolationError("Windows network inventory failed.")
        return json.loads(result.stdout)
    except (OSError, subprocess.SubprocessError, UnicodeError, ValueError):
        raise IsolationError("Windows network inventory unavailable or invalid.") from None


def records(data, key):
    rows = data.get(key)
    if not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows):
        raise IsolationError("Incomplete Windows network inventory.")
    return rows


def index(row):
    value = row.get("index")
    if type(value) is not int or value <= 0:
        raise IsolationError("Invalid network interface index.")
    return value


def family(row):
    value = row.get("family")
    if not isinstance(value, str) or value not in FAMILIES:
        raise IsolationError("Unknown address family.")
    return value


def address(row, key, version, network=False):
    value = row.get(key)
    location = f"{key}, interface {index(row)}, IPv{version}"
    if not isinstance(value, str):
        raise IsolationError(f"Invalid network address ({location}).")
    scoped = "%" in value
    if scoped:
        # Windows can return numeric IPv6 zone identifiers. The zone must
        # agree with the inventory's interface, not merely be stripped.
        # A scoped next hop remains a gateway and is rejected by validate().
        match = re.fullmatch(r"([^%/]+)%([1-9][0-9]*)(/[0-9]+)?", value)
        if (version != 6 or match is None
                or match.group(2) != str(index(row))
                or bool(match.group(3)) != network):
            raise IsolationError(f"Invalid IPv6 scope ({location}).")
        value = match.group(1) + (match.group(3) or "")
    try:
        parsed = ipaddress.ip_network(value, strict=True) if network else ipaddress.ip_address(value)
    except ValueError:
        raise IsolationError(f"Invalid network address ({location}).") from None
    if parsed.version != version:
        raise IsolationError(f"Network address family mismatch ({location}).")
    if scoped:
        ip = parsed.network_address if network else parsed
        if not (ip.is_link_local or ip.is_multicast or ip.is_loopback):
            raise IsolationError(f"Unexpected IPv6 scope ({location}).")
    return parsed


def validate(data):
    """Require both loopback families and no live non-loopback interface.
    
    Dormant routes on disconnected interfaces are not evidence of egress.
    However, any non-loopback default route or gateway route is refused,
    as are unrecognized interface states. No network traffic is sent.
    """
    if not isinstance(data, dict) or type(data.get("schema")) is not int or data["schema"] != 1:
        raise IsolationError("Unknown Windows network inventory schema.")
    adapters = records(data, "adapters")
    interfaces = records(data, "interfaces")
    addresses = records(data, "addresses")
    routes = records(data, "routes")
    by_family = {}
    for row in interfaces:
        key = (index(row), family(row))
        state = row.get("state")
        if key in by_family or state not in ("Connected", "Disconnected"):
            raise IsolationError("Unknown or duplicate IP interface state.")
        by_family[key] = state
    loop = {}
    for row in addresses:
        fam = family(row)
        key = (index(row), fam)
        if key not in by_family:
            raise IsolationError("Address on an unknown interface.")
        ip = address(row, "address", FAMILIES[fam])
        if ip == ipaddress.ip_address("127.0.0.1" if fam == "IPv4" else "::1"):
            if fam in loop:
                raise IsolationError("Ambiguous loopback interface.")
            loop[fam] = key[0]
    if set(loop) != set(FAMILIES) or len(set(loop.values())) != 1:
        raise IsolationError("IPv4 and IPv6 loopback could not be verified.")
    for key, state in by_family.items():
        if key[0] == loop[key[1]]:
            if state != "Connected":
                raise IsolationError("Loopback is unavailable.")
        elif state != "Disconnected":
            raise IsolationError("A non-loopback IP interface is connected.")
    for row in adapters:
        idx = index(row)
        state = row.get("state")
        if idx in loop.values() or not isinstance(state, str) or state.casefold() not in INACTIVE:
            raise IsolationError("A network adapter is active or its state is unknown.")
    loop_routes = set()
    for row in routes:
        fam = family(row)
        idx = index(row)
        if (idx, fam) not in by_family:
            raise IsolationError("Route on an unknown interface.")
        dest = address(row, "destination", FAMILIES[fam], network=True)
        hop = address(row, "next_hop", FAMILIES[fam])
        if idx == loop[fam]:
            # Only local host, link-local multicast/broadcast and loopback
            # routes can be present on loopback. Never trust a default route.
            if not hop.is_unspecified or dest.prefixlen == 0:
                raise IsolationError("Unexpected loopback gateway route.")
            if dest == ipaddress.ip_network("127.0.0.0/8" if fam == "IPv4" else "::1/128"):
                loop_routes.add(fam)
            allowed = (["127.0.0.0/8", "224.0.0.0/4", "255.255.255.255/32"]
                       if fam == "IPv4" else ["::1/128", "ff00::/8"])
            if not any(dest.subnet_of(ipaddress.ip_network(net)) for net in allowed):
                raise IsolationError("Unexpected non-local route on loopback.")
        elif dest.prefixlen == 0 or not hop.is_unspecified:
            raise IsolationError("A non-loopback default or gateway route remains.")
    if loop_routes != set(FAMILIES):
        raise IsolationError("Missing IPv4 or IPv6 loopback route.")
    return True


def check():
    return validate(inventory())


def main():
    argparse.ArgumentParser(description=__doc__).parse_args()
    try:
        check()
    except IsolationError as exc:
        print("REFUSED:", exc, file=sys.stderr)
        return 1
    print("PASS: disconnected-host snapshot (not a network jail or egress proof).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
