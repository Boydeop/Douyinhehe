"""Task state and cooperative cancellation shared by Qt and processing adapters."""
from __future__ import annotations

import contextvars
import threading
import uuid
from concurrent.futures import CancelledError
from contextlib import contextmanager
from dataclasses import dataclass, field
from pathlib import Path
from enum import Enum, auto
from typing import Callable, Generic, Iterator, Literal, TypeVar

TaskState = Literal["queued", "running", "succeeded", "failed", "cancelled"]
T = TypeVar("T")
Progress = Callable[[str], None]
Task = Callable[[Progress], T]


class ErrorHandling(Enum):
    HANDLED = auto()


class TaskCancelled(CancelledError, Generic[T]):
    def __init__(self, partial_result: T):
        super().__init__("Đã hủy tác vụ.")
        self.partial_result = partial_result


@dataclass
class TaskRecord:
    title: str
    resource: str = "general"
    clip: Path | None = None
    id: str = field(default_factory=lambda: uuid.uuid4().hex)
    state: TaskState = "queued"
    progress: str = ""
    partial_result: object | None = None
    cancel_requested: threading.Event = field(default_factory=threading.Event, repr=False)

    @property
    def active(self) -> bool:
        return self.state in {"queued", "running"}


_CURRENT: contextvars.ContextVar[TaskRecord | None] = contextvars.ContextVar("douyinhehe_task", default=None)


@contextmanager
def task_context(task: TaskRecord) -> Iterator[None]:
    token = _CURRENT.set(task)
    try:
        yield
    finally:
        _CURRENT.reset(token)


def check_cancelled() -> None:
    task = _CURRENT.get()
    if task is not None and task.cancel_requested.is_set():
        raise CancelledError("Đã hủy tác vụ.")


def cancellation_requested() -> bool:
    task = _CURRENT.get()
    return bool(task and task.cancel_requested.is_set())



def current_task() -> TaskRecord | None:
    return _CURRENT.get()
