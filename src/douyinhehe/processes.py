"""Cancellable subprocess execution that drains pipes and reaps owned processes."""
from __future__ import annotations

import os
import signal
import subprocess
import time
from typing import Callable

from .tasks import check_cancelled, current_task


def run_process(command: list[str], *, timeout: float, on_output: Callable[[str], None] | None = None, **kwargs) -> subprocess.CompletedProcess:
    check_cancelled()
    kwargs.pop("check", None)
    if current_task() is None and on_output is None:
        return subprocess.run(command, capture_output=True, timeout=timeout, check=False, **kwargs)
    data = kwargs.pop("input", None)
    if data is not None:
        kwargs["stdin"] = subprocess.PIPE
    if os.name == "nt":
        kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    else:
        kwargs["start_new_session"] = True
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **kwargs)
    deadline = time.monotonic() + timeout
    try:
        while True:
            check_cancelled()
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise subprocess.TimeoutExpired(command, timeout)
            try:
                stdout, stderr = process.communicate(input=data, timeout=min(0.15, remaining))
                if on_output:
                    on_output(stdout.decode("utf-8", "replace") if isinstance(stdout, bytes) else stdout)
                return subprocess.CompletedProcess(command, process.returncode, stdout, stderr)
            except subprocess.TimeoutExpired as exc:
                data = None
                if on_output and exc.output:
                    output = exc.output.decode("utf-8", "replace") if isinstance(exc.output, bytes) else exc.output
                    on_output(output[-4096:])
                continue
    finally:
        if process.poll() is None:
            if os.name == "nt":
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               capture_output=True, timeout=10, check=False)
            else:
                try:
                    if hasattr(os, "killpg"):
                        os.killpg(process.pid, signal.SIGTERM)
                    else:
                        process.terminate()
                except ProcessLookupError:
                    pass
            try:
                process.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate()
