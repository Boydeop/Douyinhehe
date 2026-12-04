"""Qt job dispatch with separate queues for render, ASR and ordinary I/O."""
from __future__ import annotations

import traceback
from concurrent.futures import CancelledError
from typing import Any, Callable

from PySide6.QtCore import QObject, QRunnable, QThreadPool, Signal
from PySide6.QtWidgets import QMessageBox

from .logging_support import redact, write_exception

Task = Callable[[Callable[[str], None]], Any]


class WorkerSignals(QObject):
    progress = Signal(str)
    completed = Signal(object)
    failed = Signal(str)
    cancelled = Signal()


class Work(QRunnable):
    def __init__(self, fn: Task):
        super().__init__()
        self.fn = fn
        self.signals = WorkerSignals()

    def run(self) -> None:
        try:
            result = self.fn(self.signals.progress.emit)
        except CancelledError:
            self.signals.cancelled.emit()
        except Exception as exc:
            write_exception(traceback.format_exc())
            self.signals.failed.emit(redact(f"{type(exc).__name__}: {exc}")[:1400])
        else:
            self.signals.completed.emit(result)


class JobRunner(QObject):
    def __init__(self, view):
        super().__init__(view)
        self.view = view
        self.pools: dict[str, QThreadPool] = {}
        for name, count in (("general", 2), ("render", 1), ("asr", 1)):
            pool = QThreadPool(self)
            pool.setMaxThreadCount(count)
            self.pools[name] = pool
        self.workers: set[Work] = set()

    def submit(self, title: str, fn: Task, on_done=None, on_error=None, *,
               resource: str = "general", on_progress=None, on_cancel=None) -> None:
        pool = self.pools[resource]
        work = Work(fn)
        self.workers.add(work)
        work.signals.progress.connect(self.view.log)
        if on_progress:
            work.signals.progress.connect(on_progress)

        def failure(error):
            self.workers.discard(work)
            self.view.log(f"✗ {title}: {error}")
            if on_error:
                on_error(error)
            QMessageBox.warning(self.view, title, redact(error)[:1400])

        def success(value):
            self.workers.discard(work)
            try:
                if on_done:
                    on_done(value)
            except Exception as exc:
                write_exception(traceback.format_exc())
                failure(redact(f"{type(exc).__name__}: {exc}"))
            else:
                self.view.log(f"✓ {title}: hoàn tất")

        def cancelled():
            self.workers.discard(work)
            self.view.log(f"Đã hủy: {title}")
            if on_cancel:
                on_cancel()

        work.signals.completed.connect(success)
        work.signals.failed.connect(failure)
        work.signals.cancelled.connect(cancelled)
        self.view.log(f"▶ {title}")
        pool.start(work)
