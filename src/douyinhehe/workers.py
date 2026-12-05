"""Qt job dispatch with separate queues for render, ASR and ordinary I/O."""
from __future__ import annotations

import traceback
from concurrent.futures import CancelledError
from typing import Any, Callable

from PySide6.QtCore import QObject, QRunnable, QThreadPool, Signal
from PySide6.QtWidgets import QMessageBox

from .logging_support import redact, write_exception
from .view_contracts import WorkerView
from .tasks import TaskRecord, task_context, check_cancelled

Task = Callable[[Callable[[str], None]], Any]


class WorkerSignals(QObject):
    started = Signal()
    progress = Signal(str)
    completed = Signal(object)
    failed = Signal(str)
    cancelled = Signal()


class Work(QRunnable):
    def __init__(self, fn: Task, record: TaskRecord | None = None):
        super().__init__()
        self.fn = fn
        self.record = record or TaskRecord("Tác vụ")
        self.signals = WorkerSignals()

    def run(self) -> None:
        try:
            with task_context(self.record):
                check_cancelled()
                self.signals.started.emit()
                result = self.fn(self.signals.progress.emit)
        except CancelledError:
            self.signals.cancelled.emit()
        except Exception as exc:
            write_exception(traceback.format_exc())
            self.signals.failed.emit(redact(f"{type(exc).__name__}: {exc}")[:1400])
        else:
            self.signals.completed.emit(result)


class JobRunner(QObject):
    changed = Signal()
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
        self.workers: set[Work] = set()
        self.records: dict[str, TaskRecord] = {}

    def submit(self, title: str, fn: Task, on_done=None, on_error=None, *,
               resource: str = "general", on_progress=None, on_cancel=None,
               priority: int = 0, clip=None) -> TaskRecord:
        pool = self.pools[resource]
        record = TaskRecord(title, resource=resource, clip=clip)
        self.records[record.id] = record
        work = Work(fn, record)
        self.workers.add(work)
        def started():
            record.state = "running"
            self.changed.emit()

        def progress(message):
            record.progress = message
            self.view.log(message)
            self.changed.emit()

        work.signals.started.connect(started)
        work.signals.progress.connect(progress)
        if on_progress:
            work.signals.progress.connect(on_progress)

        def failure(error):
            self.workers.discard(work)
            record.state = "failed"
            self.changed.emit()
            self.view.log(f"✗ {title}: {error}")
            if on_error:
                on_error(error)
            QMessageBox.warning(self.view.dialog_parent, title, redact(error)[:1400])

        def success(value):
            self.workers.discard(work)
            try:
                if on_done:
                    on_done(value)
            except Exception as exc:
                write_exception(traceback.format_exc())
                failure(redact(f"{type(exc).__name__}: {exc}"))
            else:
                record.state = "succeeded"
                self.changed.emit()
                self.view.log(f"✓ {title}: hoàn tất")

        def cancelled():
            self.workers.discard(work)
            record.state = "cancelled"
            self.changed.emit()
            self.view.log(f"Đã hủy: {title}")
            if on_cancel:
                on_cancel()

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
