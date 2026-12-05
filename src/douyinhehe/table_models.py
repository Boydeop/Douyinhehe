"""Bounded Qt table rendering for history, queue, task and report records."""
from __future__ import annotations

from typing import Callable

from PySide6.QtCore import QAbstractTableModel, QModelIndex, Qt
from PySide6.QtWidgets import QHBoxLayout, QLabel, QPushButton, QTableView, QVBoxLayout, QWidget


class RecordTableModel(QAbstractTableModel):
    def __init__(self, columns: tuple[tuple[str, str], ...], parent=None):
        super().__init__(parent)
        self.columns = columns
        self.records: list[dict] = []
        self.offset = 0
        self.page_size = 50

    def rowCount(self, parent=QModelIndex()):
        return 0 if parent.isValid() else min(self.page_size, max(0, len(self.records) - self.offset))

    def columnCount(self, parent=QModelIndex()):
        return len(self.columns)

    def data(self, index, role=Qt.ItemDataRole.DisplayRole):
        if not index.isValid():
            return None
        if role in {Qt.ItemDataRole.DisplayRole, Qt.ItemDataRole.ToolTipRole}:
            value = self.records[self.offset + index.row()].get(self.columns[index.column()][0], "")
            if self.columns[index.column()][0] == "status":
                value = {"queued": "Đang chờ", "pending": "Đang chờ", "running": "Đang xử lý",
                         "succeeded": "Thành công", "done": "Thành công", "failed": "Lỗi",
                         "cancelled": "Đã hủy", "sending": "Đang gửi", "unknown": "Cần đối soát",
                         "accepted": "API đã nhận", "rejected": "Bị từ chối", "not_sent": "Chưa tạo bài"}.get(value, value)
            return str(value)
        return None

    def headerData(self, section, orientation, role=Qt.ItemDataRole.DisplayRole):
        if role == Qt.ItemDataRole.DisplayRole and orientation == Qt.Orientation.Horizontal:
            return self.columns[section][1]
        return None

    def replace(self, records: list[dict], *, offset: int = 0) -> None:
        if (records and self.records and "id" in records[0] and offset == self.offset
                and [row.get("id") for row in records] == [row.get("id") for row in self.records]):
            changed = [index for index in range(offset, min(offset + self.page_size, len(records)))
                       if records[index] != self.records[index]]
            self.records = records
            for index in changed:
                row = index - offset
                self.dataChanged.emit(self.index(row, 0), self.index(row, len(self.columns) - 1))
            return
        self.beginResetModel()
        self.records = records
        self.offset = offset
        self.endResetModel()

    def update_record(self, identifier: str, changes: dict) -> None:
        for index, record in enumerate(self.records):
            if record.get("id") == identifier:
                self.records[index] = record | changes
                row = index - self.offset
                if 0 <= row < self.rowCount():
                    self.dataChanged.emit(self.index(row, 0), self.index(row, len(self.columns) - 1))
                return


class RecordTable(QWidget):
    def __init__(self, columns: tuple[tuple[str, str], ...], *, page_size: int = 50, parent=None):
        super().__init__(parent)
        self.model = RecordTableModel(columns, self)
        self.model.page_size = page_size
        self.fetch_page: Callable[[int], list[dict]] | None = None
        self.fetch_async: Callable[[int], None] | None = None
        self._pending_selection: dict | None = None
        self.page = 0
        self.view = QTableView()
        self.view.setModel(self.model)
        self.view.setSelectionBehavior(QTableView.SelectionBehavior.SelectRows)
        self.view.setSelectionMode(QTableView.SelectionMode.SingleSelection)
        self.view.setAlternatingRowColors(True)
        self.view.horizontalHeader().setStretchLastSection(True)
        self.view.setMinimumHeight(140)
        self.previous = QPushButton("Trước")
        self.next = QPushButton("Tiếp")
        self.label = QLabel()
        self.previous.clicked.connect(lambda: self.show_page(self.page - 1))
        self.next.clicked.connect(lambda: self.show_page(self.page + 1))
        row = QHBoxLayout()
        row.addWidget(self.previous)
        row.addWidget(self.label, 1)
        row.addWidget(self.next)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.addWidget(self.view)
        layout.addLayout(row)
        self.set_records([])

    def set_records(self, records: list[dict]) -> None:
        selected = self.selected_record()
        selected_id = selected.get("id") if selected else None
        self.fetch_page = None
        self.fetch_async = None
        self.view.setEnabled(True)
        index = (next((index for index, row in enumerate(records) if row.get("id") == selected_id), None)
                 if selected_id is not None else None)
        self.page = index // self.model.page_size if index is not None else 0
        self.model.replace(records, offset=self.page * self.model.page_size)
        if index is not None:
            self.view.selectRow(index - self.model.offset)
        self._buttons()

    def set_query(self, fetch_page: Callable[[int], list[dict]], *, reset: bool = False) -> None:
        self.fetch_async = None
        self.fetch_page = fetch_page
        self.show_page(0 if reset else self.page)

    def set_async_query(self, fetch_page: Callable[[int], None], *, reset: bool = False) -> None:
        self.fetch_page = None
        self.fetch_async = fetch_page
        self.show_page(0 if reset else self.page)

    def apply_page(self, records: list[dict], page: int) -> None:
        selected = self._pending_selection
        self._pending_selection = None
        self.page = page
        self.model.replace(records)
        if selected:
            for index, row in enumerate(records[:self.model.page_size]):
                if row.get("id") == selected.get("id"):
                    self.view.selectRow(index)
                    break
        self.view.setEnabled(True)
        self._buttons()

    def fail_page(self, message: str) -> None:
        self.model.replace([])
        self.view.setEnabled(True)
        self._buttons()
        self.label.setText(message)

    def show_page(self, page: int) -> None:
        selected = self.selected_record()
        selected_id = selected.get("id") if selected else None
        self.page = max(0, page)
        if self.fetch_async:
            self._pending_selection = selected
            self.view.setEnabled(False)
            self.previous.setEnabled(False)
            self.next.setEnabled(False)
            self.label.setText(f"Đang tải trang {self.page + 1}…")
            self.fetch_async(self.page)
            return
        if self.fetch_page:
            records = self.fetch_page(self.page * self.model.page_size)
            if not records and self.page:
                self.page = 0
                records = self.fetch_page(0)
            self.model.replace(records)
            if selected_id is not None:
                index = next((index for index, row in enumerate(records) if row.get("id") == selected_id), None)
                if index is not None and index < self.model.page_size:
                    self.view.selectRow(index)
        else:
            self.model.replace(self.model.records, offset=self.page * self.model.page_size)
        self._buttons()

    def _buttons(self) -> None:
        self.previous.setEnabled(self.page > 0)
        if self.fetch_page or self.fetch_async:
            has_next = len(self.model.records) > self.model.page_size
        else:
            has_next = (self.page + 1) * self.model.page_size < len(self.model.records)
        self.next.setEnabled(has_next)
        self.label.setText(f"Trang {self.page + 1}" if self.model.records else "Chưa có dữ liệu")

    def selected_record(self) -> dict | None:
        if self.fetch_async and not self.view.isEnabled():
            return None
        index = self.view.currentIndex()
        if not index.isValid():
            return None
        return self.model.records[self.model.offset + index.row()]
