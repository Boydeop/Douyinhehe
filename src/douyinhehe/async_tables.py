"""Background SQL pages with generation checks across filters and navigation."""
from __future__ import annotations

from dataclasses import dataclass
from typing import Callable, TYPE_CHECKING
from .table_models import RecordTable
from .tasks import ErrorHandling, TaskRecord, check_cancelled
from .requests import LatestRequest

if TYPE_CHECKING:
    from .view_contracts import DesktopView


@dataclass(frozen=True)
class PageResult:
    records: list[dict]
    page: int


class SQLPageLoader:
    def __init__(self, view: DesktopView, table: RecordTable, title: str):
        self.view = view
        self.table = table
        self.title = title
        self.latest = LatestRequest()
        self.read: Callable[[int], list[dict]] = lambda offset: []

    def refresh(self, read: Callable[[int], list[dict]], *, reset: bool = False) -> None:
        self.read = read
        self.table.set_async_query(self.request_page, reset=reset)

    def request_page(self, page: int) -> None:
        generation = self.latest.begin(self.view.jobs.cancel)
        read = self.read
        page_size = self.table.model.page_size

        def task(_progress) -> PageResult:
            check_cancelled()
            try:
                records = read(page * page_size)
                actual_page = page
                if not records and page:
                    records = read(0)
                    actual_page = 0
            except Exception:
                check_cancelled()
                raise
            check_cancelled()
            return PageResult(records, actual_page)

        def done(result: PageResult):
            if self.latest.current(generation):
                self.table.apply_page(result.records, result.page)

        def failed(message: str):
            if self.latest.current(generation):
                self.table.fail_page(message)

        def error(message: str) -> ErrorHandling:
            if self.latest.current(generation):
                failed('Không tải được. Hãy làm mới.')
                self.view.alert(message)
            return ErrorHandling.HANDLED

        record = self.view.job(self.title, task, done, error,
                                    on_cancel=lambda: failed('Đã hủy tải dữ liệu.'))
        self.latest.attach(generation, record)
