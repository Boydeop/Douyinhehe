"""A shared UI-thread gate for latest-request-only asynchronous results."""
from __future__ import annotations
from typing import Callable
from .tasks import TaskRecord


class LatestRequest:
    def __init__(self):
        self.generation = 0
        self.record: TaskRecord | None = None

    def begin(self, cancel: Callable[[str], None] | None = None) -> int:
        self.generation += 1
        if self.record and cancel:
            cancel(self.record.id)
        self.record = None
        return self.generation

    def current(self, token: int) -> bool:
        return token == self.generation

    def attach(self, token: int, record: TaskRecord | None) -> None:
        if self.current(token):
            self.record = record
        elif record:
            record.cancel_requested.set()
