"""Shared streaming hashes and atomic text publication on the destination filesystem."""
from __future__ import annotations

import hashlib
import os
import tempfile
from concurrent.futures import CancelledError
from pathlib import Path
from typing import Callable


def file_sha256(path: Path, *, cancelled: Callable[[], bool] | None = None,
                progress: Callable[[int, int], None] | None = None) -> str:
    digest = hashlib.sha256()
    total = Path(path).stat().st_size
    completed = 0
    with Path(path).open("rb") as stream:
        while True:
            if cancelled and cancelled():
                raise CancelledError("Đã hủy đọc file.")
            chunk = stream.read(1024 * 1024)
            if not chunk:
                break
            digest.update(chunk)
            completed += len(chunk)
            if progress:
                progress(completed, total)
    return digest.hexdigest()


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
        os.replace(temporary, path)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)
    return path
