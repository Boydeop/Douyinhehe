"""Typed controller/view boundary for the desktop workflows."""
from __future__ import annotations

from pathlib import Path
from typing import Callable, Protocol, TYPE_CHECKING, TypeVar
from PySide6.QtWidgets import (
    QWidget, QLineEdit, QPlainTextEdit, QCheckBox, QComboBox, QSpinBox,
    QDoubleSpinBox, QPushButton, QProgressBar, QLabel, QGroupBox, QDateTimeEdit,
)
from .core import Store
from .tasks import Task, TaskRecord

T = TypeVar("T")

if TYPE_CHECKING:
    from .editor_workspace import EditorWorkspace
    from .workers import JobRunner
    from .channel_settings import ChannelSettings
    from .table_models import RecordTable


class WorkerView(Protocol):
    dialog_parent: QWidget

    def log(self, message: object) -> None: ...


class DesktopView(WorkerView, Protocol):
    jobs: JobRunner
    affiliate_report: QLineEdit
    batch_manifest: QLineEdit
    batch_out: QLineEdit
    batch_run: QPushButton
    batch_status: QComboBox
    batch_summary: QLabel
    batch_view: RecordTable
    channel_settings: ChannelSettings
    check_commercial: QCheckBox
    check_derivative: QCheckBox
    delivery_credit: QPlainTextEdit
    delivery_file: QLineEdit
    delivery_platform: QComboBox
    delivery_result: QPlainTextEdit
    dialog_parent: QWidget
    down_button: QPushButton
    down_detect: QLabel
    down_engine: QLabel
    down_folder: QLineEdit
    down_history: RecordTable
    down_limit: QSpinBox
    down_mode: QComboBox
    down_niche: QComboBox
    down_open_studio: QPushButton
    down_progress: QProgressBar
    down_selected_btn: QPushButton
    download_urls: QPlainTextEdit
    editor_workspace: EditorWorkspace
    enqueue_manifest_button: QPushButton
    local_folder: QLineEdit
    local_manifest_button: QPushButton
    local_rights: QCheckBox
    manifest_cancel: QPushButton
    manifest_progress: QProgressBar
    metric_fields: list[QSpinBox | QDoubleSpinBox]
    piper_exe: QLineEdit
    piper_model: QLineEdit
    postiz_advanced: QGroupBox
    postiz_base: QLineEdit
    postiz_caption: QPlainTextEdit
    postiz_date: QDateTimeEdit
    postiz_file: QLineEdit
    postiz_integrations: QPlainTextEdit
    postiz_review: QCheckBox
    product_campaign: QLineEdit
    product_link: QLineEdit
    product_name: QLineEdit
    product_niche: QComboBox
    products_view: RecordTable
    publication_receipts: RecordTable
    receipt_status: QComboBox
    receipt_search: QLineEdit
    report_summary: QLabel
    report_source: QLabel
    report_status: QLabel
    report_table: RecordTable
    schedule_button: QPushButton
    store: Store
    stt_file: QLineEdit
    stt_model: QComboBox
    translate_confirm: QCheckBox
    translate_context: QPlainTextEdit
    translate_dest: QLineEdit
    translate_glossary: QPlainTextEdit
    translate_model: QLineEdit
    translate_niche: QComboBox
    translate_review: QCheckBox
    translate_src: QLineEdit
    voice_dest: QLineEdit
    voice_engine: QComboBox
    voice_text: QPlainTextEdit

    def alert(self, error: object) -> None: ...
    def refresh_batch(self) -> None: ...
    def refresh_sources(self) -> None: ...
    def refresh_download_history(self) -> None: ...
    def refresh_products(self) -> None: ...

    def job(self, title: str, fn: Task[T],
            on_done: Callable[[T], object] | None = None,
            on_error: Callable[[str], object] | None = None, *,
            resource: str = "general", on_progress: Callable[[str], object] | None = None,
            on_cancel: Callable[[], object] | None = None,
            on_partial: Callable[[T], object] | None = None,
            priority: int = 0, clip: Path | None = None) -> TaskRecord: ...
