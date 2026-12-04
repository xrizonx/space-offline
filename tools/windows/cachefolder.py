"""Native Windows current-user resource cache configuration; no network access."""
import json
import os
from pathlib import Path

KEY = r"Software\CCP\EVEONLINE"
VALUE = "CACHEFOLDER"
RECEIPT = ".eveoffline-cachefolder-prior.json"


def registry():
    import winreg
    return winreg


def read_value(reg=None):
    reg = reg or registry()
    try:
        with reg.OpenKey(reg.HKEY_CURRENT_USER, KEY, 0, reg.KEY_QUERY_VALUE) as key:
            value, kind = reg.QueryValueEx(key, VALUE)
    except FileNotFoundError:
        return None
    if kind not in (reg.REG_SZ, reg.REG_EXPAND_SZ) or not isinstance(value, str):
        raise ValueError("CACHEFOLDER has an unsupported registry type; leave it unchanged.")
    return {"value": value, "type": kind}


def desired(client):
    client = Path(client).resolve(strict=True)
    if client.name.casefold() != "tq-offline" or not (client.parent / "ResFiles").is_dir():
        raise ValueError("Expected tq-offline with sibling ResFiles.")
    return str(client.parent)


def matches(current, target, reg=None):
    if current is None:
        return False
    reg = reg or registry()
    value = current["value"]
    if current["type"] == reg.REG_EXPAND_SZ:
        value = reg.ExpandEnvironmentStrings(value)
    path = Path(value)
    return path.is_absolute() and os.path.normcase(os.path.realpath(path)) == os.path.normcase(os.path.realpath(target))


def check(client, reg=None):
    target = desired(client)
    try:
        current = read_value(reg)
        if matches(current, target, reg):
            return True, [f"cachefolder: CACHEFOLDER {target} holds ResFiles: ok"]
        actual = "unset" if current is None else repr(current["value"])
        return False, [f"cachefolder: CACHEFOLDER is {actual}; expected {target}",
                       "          Run Prepare-Client.cmd and approve the current-user cache setting."]
    except (OSError, ValueError) as exc:
        return False, [f"cachefolder: cannot verify current-user CACHEFOLDER: {exc}"]


def receipt_path(client):
    path = Path(client) / RECEIPT
    if path.is_symlink() or (path.exists() and
            (not path.is_file() or path.stat().st_nlink != 1 or
             getattr(path.lstat(), "st_file_attributes", 0) & 0x400)):
        raise ValueError("Linked or invalid CACHEFOLDER backup refused.")
    return path


def read_receipt(path, target, reg):
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or data.get("schema") != 1 or data.get("target") != target:
        raise ValueError("CACHEFOLDER backup does not match this client.")
    old = data.get("prior")
    if "prior" not in data or (old is not None and
            (not isinstance(old, dict) or not isinstance(old.get("value"), str)
             or old.get("type") not in (reg.REG_SZ, reg.REG_EXPAND_SZ))):
        raise ValueError("Invalid CACHEFOLDER backup; refusing registry changes.")
    return data


def write_value(value, reg):
    if value is None:
        try:
            with reg.OpenKey(reg.HKEY_CURRENT_USER, KEY, 0, reg.KEY_SET_VALUE) as key:
                reg.DeleteValue(key, VALUE)
        except FileNotFoundError:
            pass
    else:
        with reg.CreateKeyEx(reg.HKEY_CURRENT_USER, KEY, 0, reg.KEY_SET_VALUE) as key:
            reg.SetValueEx(key, VALUE, 0, value["type"], value["value"])


def configure(client, confirmed=False, reg=None):
    """Change only CACHEFOLDER, with explicit consent and an exclusive prior record."""
    reg = reg or registry()
    target = desired(client)
    current = read_value(reg)
    path = receipt_path(client)
    data = read_receipt(path, target, reg) if path.exists() else None
    if matches(current, target, reg):
        print(f"cachefolder: CACHEFOLDER {target} holds ResFiles: ok", flush=True)
        return
    if not confirmed:
        raise ValueError(f"Current-user CACHEFOLDER must point to {target}. "
                         "Approve the cache change separately or pass --confirm-cache-write.")
    if data is not None and current != data["prior"]:
        raise ValueError("CACHEFOLDER changed since this client's backup was made; "
                         "review the existing backup and registry setting before continuing.")
    if data is None:
        data = {"schema": 1, "target": target, "prior": current}
        with path.open("x", encoding="utf-8") as stream:
            json.dump(data, stream, indent=2)
            stream.flush()
            os.fsync(stream.fileno())
    if read_value(reg) != current:
        raise ValueError("CACHEFOLDER changed during preparation; no registry write performed.")
    write_value({"value": target, "type": reg.REG_SZ}, reg)
    ok, lines = check(client, reg)
    if not ok:
        raise ValueError("; ".join(lines))
    print(lines[0], flush=True)
    print(f"cachefolder: original registry value recorded in {path}", flush=True)


def restore(client, confirmed=False, reg=None):
    """Restore only our exact value; never overwrite a later external change."""
    path = receipt_path(client)
    if not path.exists():
        return
    reg = reg or registry()
    target = str(Path(client).resolve(strict=True).parent)
    data = read_receipt(path, target, reg)
    if not confirmed:
        print(f"cachefolder: retained prior record {path}; use Restore with cache consent.", flush=True)
        return
    current = read_value(reg)
    if current != data["prior"]:
        if current != {"value": target, "type": reg.REG_SZ}:
            print(f"cachefolder: changed externally; left alone and retained {path}", flush=True)
            return
        write_value(data["prior"], reg)
        if read_value(reg) != data["prior"]:
            raise ValueError("CACHEFOLDER restore verification failed; keep the prior record.")
    path.unlink()
    print("cachefolder: prior current-user registry value restored", flush=True)
