"""Shared streaming hashes and atomic text publication on the destination filesystem."""
from __future__ import annotations

import hashlib
from collections import OrderedDict
import os
import sys
import tempfile
import threading
import time
from concurrent.futures import CancelledError
from pathlib import Path
from typing import Callable

_TEXT_WRITE_LOCK = threading.Lock()
_HASH_LOCK = threading.Lock()
_HASH_CACHE: OrderedDict[tuple, str] = OrderedDict()


def file_sha256(path: Path, *, cancelled: Callable[[], bool] | None = None,
                progress: Callable[[int, int], None] | None = None) -> str:
    from .tasks import check_cancelled
    check_cancelled()
    if cancelled and cancelled():
        raise CancelledError("Đã hủy đọc file.")
    path = Path(path).resolve()
    before = path.stat()
    signature = (str(path), before.st_dev, before.st_ino, before.st_size,
                 before.st_mtime_ns, before.st_ctime_ns)
    with _HASH_LOCK:
        cached = _HASH_CACHE.get(signature)
        if cached is not None:
            _HASH_CACHE.move_to_end(signature)
    if cached is not None:
        if progress:
            progress(before.st_size, before.st_size)
        return cached
    digest = hashlib.sha256()
    completed = 0
    with path.open("rb") as stream:
        while True:
            check_cancelled()
            if cancelled and cancelled():
                raise CancelledError("Đã hủy đọc file.")
            chunk = stream.read(1024 * 1024)
            if not chunk:
                break
            digest.update(chunk)
            completed += len(chunk)
            if progress:
                progress(completed, before.st_size)
    after = path.stat()
    if (before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns, before.st_ctime_ns) != (
            after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns, after.st_ctime_ns):
        raise ValueError(f"File thay đổi trong khi đọc: {path.name}")
    result = digest.hexdigest()
    with _HASH_LOCK:
        _HASH_CACHE[signature] = result
        _HASH_CACHE.move_to_end(signature)
        while len(_HASH_CACHE) > 2048:
            _HASH_CACHE.popitem(last=False)
    return result


def atomic_write_text(path: Path, content: str) -> Path:
    """Publish complete UTF-8 text, with a unique temporary file for each writer."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary: Path | None = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", newline="\n",
                                         prefix="." + path.name + "-", suffix=".tmp",
                                         dir=path.parent, delete=False) as stream:
            temporary = Path(stream.name)
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
        with _TEXT_WRITE_LOCK:
            for attempt in range(6):
                try:
                    os.replace(temporary, path)
                    break
                except PermissionError as exc:
                    # NTFS can briefly deny replacement while another process or
                    # antivirus scanner retains a destination handle.
                    if sys.platform != "win32" or exc.winerror not in {5, 32, 33} or attempt == 5:
                        raise
                    time.sleep(0.02 * 2 ** attempt)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)
    return path
