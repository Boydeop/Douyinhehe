"""Versioned references to verified local media assets."""
from __future__ import annotations

import hashlib
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

from .file_ops import file_sha256


@dataclass(frozen=True)
class AssetRef:
    id: str
    path: Path
    sha256: str
    version: int = 1

    @classmethod
    def inspect(cls, path: Path, *, version: int = 1,
                cancelled: Callable[[], bool] | None = None) -> "AssetRef":
        path = Path(path).resolve()
        digest = file_sha256(path, cancelled=cancelled)
        identity = hashlib.sha256((str(path) + "\0" + digest).encode()).hexdigest()
        return cls(identity, path, digest, version)

    def verify(self) -> None:
        if file_sha256(self.path) != self.sha256:
            raise ValueError(f"Asset đã thay đổi kể từ khi xếp hàng: {self.path.name}. Nhập lại manifest.")

    def to_dict(self) -> dict:
        return {"id": self.id, "path": str(self.path), "sha256": self.sha256, "version": self.version}

    @classmethod
    def from_dict(cls, value: dict) -> "AssetRef":
        digest = str(value["sha256"])
        if len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
            raise ValueError("SHA-256 của asset không hợp lệ.")
        version = int(value.get("version", 1))
        if version < 1:
            raise ValueError("Phiên bản asset không hợp lệ.")
        return cls(str(value["id"]), Path(value["path"]).resolve(), digest, version)


def create_asset(target_hint: Path, create: Callable[[Path], Path], *, version: int = 1) -> AssetRef:
    """Generate privately, then publish a new immutable name without replacing another asset."""
    import os
    import tempfile
    import uuid
    from .tasks import check_cancelled

    hint = Path(target_hint).expanduser().resolve()
    if hint.is_dir():
        raise ValueError("Cần tên file asset đích.")
    hint.parent.mkdir(parents=True, exist_ok=True)
    suffix = hint.suffix or ".wav"
    target = hint.with_name(f"{hint.stem[:80]}-{uuid.uuid4().hex}{suffix}")
    with tempfile.TemporaryDirectory(prefix=".asset-", dir=hint.parent) as folder:
        staged = Path(folder) / ("generated" + suffix)
        check_cancelled()
        result = Path(create(staged)).resolve()
        if result != staged.resolve() or not staged.is_file() or staged.stat().st_size == 0:
            raise ValueError("Engine chưa tạo asset hợp lệ.")
        check_cancelled()
        os.link(staged, target)
    return AssetRef.inspect(target, version=version)


def file_identity(path: Path) -> tuple[int, ...]:
    stat = Path(path).stat()
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns
