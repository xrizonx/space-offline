"""Read-only ownership check for a Windows local TCP listener."""
import base64
import json
import os
from pathlib import Path
import subprocess

SCRIPT = r"""
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
try {
    $port = [int]$env:SPACE_OFFLINE_LISTENER_PORT
    $rows = @(Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction Stop |
        ForEach-Object { @{ address = [string]$_.LocalAddress; pid = [int]$_.OwningProcess } })
    @{ rows = $rows } | ConvertTo-Json -Depth 3 -Compress
    exit 0
} catch { exit 1 }
"""


def matches(data, pid):
    if type(pid) is not int or pid <= 0 or not isinstance(data, dict):
        return False
    rows = data.get("rows")
    return (isinstance(rows, list) and len(rows) == 1 and
            isinstance(rows[0], dict) and rows[0].get("address") == "127.0.0.1" and
            type(rows[0].get("pid")) is int and rows[0]["pid"] == pid)


def owned(port, pid):
    if os.name != "nt" or type(port) is not int or not 1 <= port <= 65535:
        return False
    system = Path(os.environ.get("SystemRoot", ""))
    if not system.is_absolute():
        return False
    shell = system / "System32/WindowsPowerShell/v1.0/powershell.exe"
    encoded = base64.b64encode(SCRIPT.encode("utf-16-le")).decode("ascii")
    env = os.environ.copy()
    env["SPACE_OFFLINE_LISTENER_PORT"] = str(port)
    try:
        result = subprocess.run([str(shell), "-NoLogo", "-NoProfile", "-NonInteractive",
                                 "-EncodedCommand", encoded],
                                env=env, stdin=subprocess.DEVNULL, capture_output=True,
                                encoding="ascii", errors="strict", timeout=10,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        return result.returncode == 0 and not result.stderr.strip() and matches(json.loads(result.stdout), pid)
    except (OSError, ValueError, UnicodeError, subprocess.SubprocessError):
        return False
