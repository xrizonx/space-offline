"""One native build per checkout. No writes to a live world."""
from contextlib import contextmanager
import os


@contextmanager
def hold(out):
    if os.name != "nt":
        raise RuntimeError("Native build lease requires Windows")
    import msvcrt
    out.mkdir(parents=True, exist_ok=True)
    with (out / "build.lock").open("a+b") as file:
        file.seek(0)
        try:
            msvcrt.locking(file.fileno(), msvcrt.LK_NBLCK, 1)
        except OSError:
            raise RuntimeError("Another Windows build or package holds the build lease") from None
        try:
            yield
        finally:
            file.seek(0)
            msvcrt.locking(file.fileno(), msvcrt.LK_UNLCK, 1)
