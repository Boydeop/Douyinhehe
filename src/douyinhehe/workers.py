"""Qt job dispatch with separate queues for render, ASR and ordinary I/O."""
from __future__ import annotations

import traceback
import threading
import time
from concurrent.futures import CancelledError
from typing import Callable, Generic, TypeVar, cast

from PySide6.QtCore import QObject, QRunnable, QThreadPool, QTimer, Signal
from PySide6.QtWidgets import QMessageBox

from .logging_support import redact, write_exception
from .view_contracts import WorkerView
from .tasks import ErrorHandling, Task, TaskRecord, task_context, check_cancelled

T = TypeVar("T")


class WorkerSignals(QObject):
    started = Signal()
    progress = Signal(str)
    completed = Signal(object)
    failed = Signal(str)
    cancelled = Signal(object)


class Work(QRunnable, Generic[T]):
    def __init__(self, fn: Task[T], record: TaskRecord | None = None):
        super().__init__()
        self.fn = fn
        self.record = record or TaskRecord("Tác vụ")
        self.signals = WorkerSignals()
        self._progress_lock = threading.Lock()
        self._latest: str | None = None
        self._last_emit = 0.0

    def report(self, message: str) -> None:
        with self._progress_lock:
            self._latest = message
            if time.monotonic() - self._last_emit >= .15:
                self._emit_progress()

    def _emit_progress(self) -> None:
        if self._latest is not None:
            self.signals.progress.emit(self._latest)
            self._latest = None
            self._last_emit = time.monotonic()

    def _flush_progress(self) -> None:
        with self._progress_lock:
            self._emit_progress()

    def run(self) -> None:
        try:
            with task_context(self.record):
                check_cancelled()
                self.signals.started.emit()
                result = self.fn(self.report)
        except CancelledError as exc:
            self._flush_progress()
            self.signals.cancelled.emit(getattr(exc, "partial_result", None))
        except Exception as exc:
            self._flush_progress()
            write_exception(traceback.format_exc())
            self.signals.failed.emit(redact(f"{type(exc).__name__}: {exc}")[:1400])
        else:
            self._flush_progress()
            self.signals.completed.emit(result)


class JobRunner(QObject):
    changed = Signal()
    progress_changed = Signal(str)
    def __init__(self, view: WorkerView):
        super().__init__(view.dialog_parent)
        self.view = view
        self.pools: dict[str, QThreadPool] = {}
        for name, count in (("general", 2), ("render", 1), ("asr", 1)):
            pool = QThreadPool(self)
            pool.setMaxThreadCount(count)
            self.pools[name] = pool
        self.pools["download"] = self.pools["general"]
        self.pools["batch"] = self.pools["render"]
        self.workers: set[QRunnable] = set()
        self.records: dict[str, TaskRecord] = {}
        self._progress_timer = QTimer(self)
        self._progress_timer.setInterval(150)
        self._progress_timer.timeout.connect(self._flush_pending_progress)

    def _flush_pending_progress(self):
        for work in tuple(self.workers):
            if isinstance(work, Work):
                work._flush_progress()

    def submit(self, title: str, fn: Task[T], on_done: Callable[[T], object] | None = None,
               on_error: Callable[[str], object] | None = None, *,
               resource: str = "general", on_progress: Callable[[str], object] | None = None,
               on_cancel: Callable[[], object] | None = None, on_partial: Callable[[T], object] | None = None,
               priority: int = 0, clip=None) -> TaskRecord:
        pool = self.pools[resource]
        record = TaskRecord(title, resource=resource, clip=clip)
        self.records[record.id] = record
        work = Work(fn, record)
        self.workers.add(work)
        if not self._progress_timer.isActive():
            self._progress_timer.start()
        def started():
            record.state = "running"
            self.changed.emit()

        def progress(message):
            record.progress = message
            self.view.log(message)
            self.progress_changed.emit(record.id)

        work.signals.started.connect(started)
        work.signals.progress.connect(progress)
        if on_progress:
            work.signals.progress.connect(on_progress)

        def failure(error):
            self.workers.discard(work)
            if not self.workers:
                self._progress_timer.stop()
            record.state = "failed"
            self.changed.emit()
            self.view.log(f"✗ {title}: {error}")
            handled = on_error(error) if on_error else None
            if handled is not ErrorHandling.HANDLED:
                QMessageBox.warning(self.view.dialog_parent, title, redact(error)[:1400])

        def success(value: object):
            self.workers.discard(work)
            if not self.workers:
                self._progress_timer.stop()
            try:
                if on_done:
                    on_done(cast(T, value))
            except Exception as exc:
                write_exception(traceback.format_exc())
                failure(redact(f"{type(exc).__name__}: {exc}"))
            else:
                record.state = "succeeded"
                self.changed.emit()
                self.view.log(f"✓ {title}: hoàn tất")

        def cancelled(partial: object):
            self.workers.discard(work)
            if not self.workers:
                self._progress_timer.stop()
            record.state = "cancelled"
            record.partial_result = partial
            self.changed.emit()
            self.view.log(f"Đã hủy: {title}")
            if on_cancel:
                on_cancel()
            if partial is not None and on_partial:
                on_partial(cast(T, partial))

        work.signals.completed.connect(success)
        work.signals.failed.connect(failure)
        work.signals.cancelled.connect(cancelled)
        self.view.log(f"▶ {title}")
        self.changed.emit()
        pool.start(work, priority)
        # Retain bounded completed task history while keeping every active task.
        finished = [key for key, item in self.records.items() if not item.active]
        for key in finished[:-200]:
            self.records.pop(key)
        return record

    def cancel(self, identifier: str) -> None:
        record = self.records.get(identifier)
        if record and record.active:
            record.cancel_requested.set()
            self.changed.emit()

    def cancel_resource(self, resource: str) -> None:
        for record in list(self.records.values()):
            if record.resource == resource:
                self.cancel(record.id)

    def cancel_all(self) -> None:
        for identifier in list(self.records):
            self.cancel(identifier)

    @property
    def active_count(self) -> int:
        return sum(record.active for record in self.records.values())
