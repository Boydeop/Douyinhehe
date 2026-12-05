"""Resource limits for processing and direct library callers."""
from __future__ import annotations

import os
from pathlib import Path
import threading

RENDER_LOCK = threading.RLock()
_CONFIGURED_THREADS: int | None = None


def available_cpus() -> int:
    count = os.cpu_count() or 1
    if hasattr(os, "sched_getaffinity"):
        count = min(count, len(os.sched_getaffinity(0)))
    try:
        quota, period = Path("/sys/fs/cgroup/cpu.max").read_text().split()
        if quota != "max":
            count = min(count, max(1, int(quota) // int(period)))
    except (OSError, ValueError):
        pass
    return max(1, count)


def configure_threads(value: int) -> None:
    global _CONFIGURED_THREADS
    if not 1 <= value <= available_cpus():
        raise ValueError(f"Số CPU thread cần trong khoảng 1–{available_cpus()}.")
    _CONFIGURED_THREADS = value


def cpu_threads() -> int:
    if _CONFIGURED_THREADS is not None:
        return _CONFIGURED_THREADS
    value = os.environ.get("DOUYINHEHE_CPU_THREADS")
    if value:
        result = int(value)
        if not 1 <= result <= available_cpus():
            raise ValueError("DOUYINHEHE_CPU_THREADS vượt tài nguyên máy.")
        return result
    return min(2, available_cpus())
