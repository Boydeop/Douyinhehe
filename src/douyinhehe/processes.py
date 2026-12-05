"""Incremental, bounded subprocess output and bounded cleanup of owned process groups."""
from __future__ import annotations

import codecs
import locale
import os
import signal
import subprocess
import threading
import time
from typing import Callable

from .tasks import check_cancelled

OUTPUT_LIMIT = 1024 * 1024  # per stream; diagnostic tails, never unbounded communicate() buffers


class _PipeReader:
    def __init__(self, stream, *, limit: int):
        self.stream = stream
        self.limit = limit
        self.tail = bytearray()
        self.total = 0
        self.error: OSError | None = None
        self.lock = threading.Lock()
        self.thread = threading.Thread(target=self._read, daemon=True)
        self.thread.start()

    def _read(self):
        try:
            while chunk := os.read(self.stream.fileno(), 8192):
                with self.lock:
                    self.total += len(chunk)
                    self.tail.extend(chunk)
                    if len(self.tail) > self.limit:
                        del self.tail[:-self.limit]
        except OSError as exc:
            self.error = exc

    def snapshot(self) -> tuple[int, bytes]:
        with self.lock:
            return self.total, bytes(self.tail)


def _stop_tree(process: subprocess.Popen, readers: list[_PipeReader]) -> None:
    def active() -> bool:
        return process.poll() is None or any(reader.thread.is_alive() for reader in readers)

    if os.name == "nt":
        if active():
            try:
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5, check=False)
            except (OSError, subprocess.TimeoutExpired):
                pass
    elif active():
        def send_group(value):
            try:
                if hasattr(os, "killpg"):
                    os.killpg(process.pid, value)
                elif process.poll() is None:
                    process.terminate()
            except ProcessLookupError:
                pass
        send_group(signal.SIGTERM)
        deadline = time.monotonic() + .5
        while active() and time.monotonic() < deadline:
            time.sleep(.02)
        # The group can outlive its leader; always kill the group after the grace period.
        if hasattr(signal, "SIGKILL"):
            send_group(signal.SIGKILL)
    if process.poll() is None:
        process.kill()
    try:
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        pass
    for reader in readers:
        reader.thread.join(timeout=.5)
        if not reader.thread.is_alive():
            reader.stream.close()


def run_process(command: list[str], *, timeout: float,
                on_output: Callable[[str], None] | None = None,
                output_limit: int = OUTPUT_LIMIT, **kwargs) -> subprocess.CompletedProcess:
    """Return bounded tails; callbacks receive only newly read stdout, at most every 100ms.

    On cancellation/timeout, terminate the whole owned Unix group, escalate even
    after the leader exits, and never use an unbounded final communicate().
    """
    check_cancelled()
    if output_limit < 4096:
        raise ValueError("Output buffer must be at least 4096 bytes")
    kwargs.pop("check", None)
    text_mode = kwargs.pop("text", kwargs.pop("universal_newlines", False))
    encoding = kwargs.pop("encoding", None)
    errors = kwargs.pop("errors", "strict")
    text_mode = bool(text_mode or encoding)
    encoding = encoding or locale.getpreferredencoding(False)
    data = kwargs.pop("input", None)
    if isinstance(data, str):
        data = data.encode(encoding, errors)
    if data is not None:
        kwargs["stdin"] = subprocess.PIPE
    if os.name == "nt":
        kwargs["creationflags"] = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
    else:
        kwargs["start_new_session"] = True
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0, **kwargs)
    readers = [_PipeReader(process.stdout, limit=output_limit), _PipeReader(process.stderr, limit=output_limit)]
    writer: threading.Thread | None = None
    if data is not None:
        def write_input():
            stream = process.stdin
            assert stream is not None
            try:
                view = memoryview(data)
                while view:
                    written = stream.write(view)
                    if not written:
                        raise BrokenPipeError("Process input pipe closed")
                    view = view[written:]
            except (BrokenPipeError, OSError):
                pass
            finally:
                stream.close()
        writer = threading.Thread(target=write_input, daemon=True)
        writer.start()
    deadline = time.monotonic() + timeout
    exited_at: float | None = None
    reported = 0
    decoder = codecs.getincrementaldecoder(encoding)(errors="replace")
    try:
        while True:
            check_cancelled()
            for reader in readers:
                if reader.error is not None:
                    raise OSError("Không đọc được output của tiến trình.") from reader.error
            if time.monotonic() >= deadline:
                raise subprocess.TimeoutExpired(command, timeout)
            count, stdout = readers[0].snapshot()
            if on_output and count > reported:
                fresh = stdout[-min(len(stdout), count - reported):]
                on_output(decoder.decode(fresh))
                reported = count
            if process.poll() is not None:
                if all(not reader.thread.is_alive() for reader in readers):
                    break
                exited_at = exited_at or time.monotonic()
                if time.monotonic() - exited_at > 1:
                    # Descendants holding inherited pipes cannot keep a finished
                    # command waiting indefinitely; cleanup runs in finally.
                    break
            time.sleep(.1)
        check_cancelled()
    finally:
        _stop_tree(process, readers)
        if writer:
            writer.join(timeout=.5)
    results = [reader.snapshot()[1] for reader in readers]
    if on_output:
        count, output = readers[0].snapshot()
        if count > reported:
            on_output(decoder.decode(output[-min(len(output), count - reported):]))
        if pending := decoder.decode(b"", final=True):
            on_output(pending)
    if text_mode:
        return subprocess.CompletedProcess(command, process.returncode,
            results[0].decode(encoding, errors), results[1].decode(encoding, errors))
    return subprocess.CompletedProcess(command, process.returncode, *results)
