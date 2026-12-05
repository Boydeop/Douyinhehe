"""PySide6 Vietnamese desktop interface. All blocking work runs off the UI thread."""

from __future__ import annotations

import re
from enum import Enum, auto
from typing import Callable, TypeVar, cast
from .tasks import Task, TaskRecord



from PySide6.QtCore import QDateTime, QSettings, QTimer
from PySide6.QtGui import QColor, QPalette, QKeySequence, QShortcut
from PySide6.QtWidgets import (
    QApplication, QCheckBox, QComboBox, QDateTimeEdit, QDoubleSpinBox, QFileDialog,
    QFormLayout, QGroupBox, QHBoxLayout, QLabel, QLineEdit,
    QDialog, QMainWindow, QMessageBox, QPlainTextEdit, QProgressBar, QPushButton,
    QScrollArea, QSpinBox, QVBoxLayout, QWidget, QSizePolicy,
)

from . import __version__
from .channel_settings import ChannelSettings
from .table_models import RecordTable
from .workers import JobRunner
from .ui_actions import ui_action
from .async_tables import SQLPageLoader
from .controllers.subtitles import SubtitleController
from .controllers.batch import BatchController
from .controllers.affiliate import AffiliateController
from .controllers.delivery import DeliveryController
from .controllers.publish import PublishController
from .controllers.download import DownloadController
from .controllers.settings import SettingsController
from .delivery import DESTINATIONS
from .core import KEYWORDS, Store, opportunity_score, user_data_dir
from .logging_support import redact, write_event
from .resources import available_cpus, cpu_threads, configure_threads
from .media import find_binary
from .ui_theme import PALETTES, theme_stylesheet
from PySide6.QtWidgets import QListWidget, QStackedWidget, QFrame


T = TypeVar("T")


class ClosePhase(Enum):
    IDLE = auto()
    AWAITING_SAVE = auto()
    CANCELLING = auto()
    READY = auto()


def field(hint="", initial=""):
    value = QLineEdit(initial)
    value.setPlaceholderText(hint)
    return value


def paragraph(hint="", height=100):
    value = QPlainTextEdit()
    value.setPlaceholderText(hint)
    value.setMaximumHeight(height)
    return value


def group(name):
    panel = QGroupBox(name)
    panel.setLayout(QFormLayout())
    return panel


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle(f"Douyinhehe Studio {__version__} · Creator Workspace")
        self.setMinimumSize(1080, 700)
        self.resize(1450, 900)
        self.dialog_parent = self
        self._close_phase = ClosePhase.IDLE
        self._close_snapshot: dict | None = None
        self._source_pages: SQLPageLoader | None = None
        self.store = Store()
        self.jobs = JobRunner(self)
        self.subtitles_controller = SubtitleController(self)
        self.batch_controller = BatchController(self)
        self.affiliate_controller = AffiliateController(self)
        self.delivery_controller = DeliveryController(self)
        self.publish_controller = PublishController(self)
        self.download_controller = DownloadController(self)
        self.settings_controller = SettingsController(self)
        self._studio_frame = None
        self.settings = QSettings("Douyinhehe", "Studio")
        configure_threads(min(available_cpus(), max(1, cast(int, self.settings.value("cpu_threads", cpu_threads(), type=int)))))
        self.theme_mode = str(self.settings.value("appearance", "dark"))
        if self.theme_mode not in ("light", "dark"):
            self.theme_mode = "dark"
        root = QWidget()
        root.setObjectName("workspaceRoot")
        outer = QHBoxLayout(root)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)
        sidebar = QFrame()
        sidebar.setObjectName("sidebar")
        sidebar.setFixedWidth(246)
        navbox = QVBoxLayout(sidebar)
        navbox.setContentsMargins(12, 20, 12, 15)
        brand = QLabel("◉  DOUYINHEHE")
        brand.setObjectName("brand")
        navbox.addWidget(brand)
        caption = QLabel("DESKTOP CREATOR WORKSPACE")
        caption.setObjectName("sidebarCaption")
        navbox.addWidget(caption)
        self.nav = QListWidget()
        self.nav.setObjectName("navigation")
        self.nav.setSpacing(3)
        navbox.addWidget(self.nav, 1)
        footer = QLabel("Nội dung được cấp phép  •  Xử lý cục bộ")
        footer.setObjectName("sidebarFooter")
        footer.setWordWrap(True)
        navbox.addWidget(footer)
        outer.addWidget(sidebar)
        workspace = QWidget()
        workspace.setObjectName("workspaceRoot")
        body = QVBoxLayout(workspace)
        body.setContentsMargins(20, 16, 20, 10)
        headline = QHBoxLayout()
        self.session_status = QLabel("●  Sẵn sàng")
        self.session_status.setObjectName("statusPill")
        self.session_status.setWordWrap(False)
        self.session_status.setSizePolicy(QSizePolicy.Policy.Minimum, QSizePolicy.Policy.Fixed)
        headline.addWidget(self.session_status)
        self.find_page = QLineEdit()
        self.find_page.setPlaceholderText("Tìm chức năng · Ctrl+K")
        self.find_page.setToolTip("Nhấn Enter để chuyển tới trang tìm được")
        self.find_page.setMinimumWidth(80)
        self.find_page.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        self.find_page.returnPressed.connect(self._navigate_from_search)
        headline.addWidget(self.find_page, 1)
        self.theme_button = QPushButton()
        self.theme_button.setObjectName("quietAction")
        self.theme_button.setToolTip("Chuyển giao diện sáng / tối")
        self.theme_button.clicked.connect(self.toggle_theme)
        headline.addWidget(self.theme_button)
        log_toggle = QPushButton("Nhật ký")
        log_toggle.setToolTip("Hiện hoặc ẩn nhật ký kỹ thuật")
        headline.addWidget(log_toggle)
        body.addLayout(headline)
        self.pages = QStackedWidget()
        body.addWidget(self.pages, 1)
        self.logs = QPlainTextEdit()
        # Bound UI document memory during multi-hour batch downloads.
        self.logs.document().setMaximumBlockCount(1000)
        self.logs.setReadOnly(True)
        self.logs.setMaximumHeight(120)
        self.logs.setVisible(False)
        log_toggle.clicked.connect(lambda: self.logs.setVisible(not self.logs.isVisible()))
        body.addWidget(self.logs)
        self.task_table = RecordTable((("title", "Tác vụ"), ("status", "Trạng thái"),
                                       ("progress", "Tiến độ"), ("clip", "Clip")))
        self.task_dialog = QDialog(self)
        self.task_dialog.setWindowTitle("Tác vụ")
        self.task_dialog.resize(760, 400)
        task_dialog_layout = QVBoxLayout(self.task_dialog)
        task_dialog_layout.addWidget(self.task_table)
        task_toggle = QPushButton("Tác vụ")
        task_toggle.clicked.connect(lambda: self.task_dialog.setVisible(not self.task_dialog.isVisible()))
        headline.addWidget(task_toggle)
        cancel_task = QPushButton("Hủy tác vụ đã chọn")
        cancel_task.clicked.connect(self._cancel_selected_task)
        task_layout = self.task_table.layout()
        assert task_layout is not None
        task_layout.addWidget(cancel_task)
        self.jobs.changed.connect(self._refresh_task_status)
        self.jobs.progress_changed.connect(self._update_task_progress)
        outer.addWidget(workspace, 1)
        self.setCentralWidget(root)
        for title, builder in [
            ("Khám phá", self.build_research),
            ("Tải Douyin", self.build_download),
            ("Studio chỉnh sửa", self.build_editor),
            ("Phụ đề · Dịch", self.build_translation),
            ("Affiliate", self.build_affiliate),
            ("Lên lịch", self.build_publish),
            ("Cài đặt", self.build_settings),
            ("Hàng đợi batch", self.build_batch_queue),
            ("Kiểm tra video", self.build_delivery_check),
        ]:
            widget = QWidget()
            widget.setObjectName("pageContent")
            layout = QVBoxLayout(widget)
            layout.setContentsMargins(8, 10, 10, 10)
            builder(layout)
            if title == "Studio chỉnh sửa":
                # A playable timeline must occupy the viewport, not sit inside a long form scroll.
                self.pages.addWidget(widget)
            else:
                layout.addStretch()
                scroll = QScrollArea()
                scroll.setWidgetResizable(True)
                scroll.viewport().setObjectName("pageViewport")
                scroll.setWidget(widget)
                self.pages.addWidget(scroll)
            self.nav.addItem(title)
        self.nav.currentRowChanged.connect(self.pages.setCurrentIndex)
        self.nav.currentRowChanged.connect(self._load_visible_page)
        self.nav.setCurrentRow(1)
        self._install_shortcuts()
        self._apply_theme()
        saved = self.settings.value("window_geometry")
        if saved:
            self.restoreGeometry(saved)
        self._refresh_task_status()
        self.log("Khởi động thành công. Chưa có API hay quyền đăng nào được kích hoạt mặc định.")

    def _load_visible_page(self, index: int):
        if index == 0:
            self.refresh_sources()
        elif index == 4:
            self.refresh_products()
        elif index == 5:
            self.publish_controller.refresh_receipts()
        elif index == 7:
            self.refresh_batch()

    def _apply_theme(self):
        self.setStyleSheet(theme_stylesheet(self.theme_mode))
        colors = PALETTES[self.theme_mode]
        for area in self.findChildren(QScrollArea):
            viewport = area.viewport()
            palette = viewport.palette()
            palette.setColor(QPalette.ColorRole.Window, QColor(colors["canvas"]))
            palette.setColor(QPalette.ColorRole.Base, QColor(colors["canvas"]))
            palette.setColor(QPalette.ColorRole.WindowText, QColor(colors["text"]))
            viewport.setPalette(palette)
            viewport.setAutoFillBackground(True)
        self.theme_button.setText("☀ Sáng" if self.theme_mode == "dark" else "◐ Tối")
        self.theme_button.setAccessibleName("Đổi giao diện sáng/tối")

    def toggle_theme(self):
        self.theme_mode = "light" if self.theme_mode == "dark" else "dark"
        self.settings.setValue("appearance", self.theme_mode)
        self._apply_theme()

    def _navigate_from_search(self):
        query = re.sub(r"[^\w]+", " ", self.find_page.text().casefold()).strip()
        if not query:
            return
        aliases = {
            0: ("khám phá", "từ khóa", "ngách", "nghiên cứu"),
            1: ("tải douyin", "douyin", "tải", "download", "cookie"),
            2: ("studio chỉnh sửa", "studio", "biên tập", "chỉnh sửa", "editor", "cắt", "video"),
            3: ("phụ đề dịch", "phụ đề", "dịch", "srt", "subtitle", "gemini", "giọng đọc", "tts", "voice"),
            4: ("affiliate", "hoa hồng", "sản phẩm"),
            5: ("lên lịch", "đăng bài", "postiz", "publish"),
            6: ("cài đặt", "api", "khóa", "settings"),
            7: ("hàng đợi batch", "batch video", "batch", "hàng đợi", "hàng loạt"),
            8: ("kiểm tra video", "kiểm tra", "qc", "chất lượng"),
        }
        matches = []
        for index, terms in aliases.items():
            for term in terms:
                exact = query == term
                contained = bool(re.search(r"(?<!\w)" + re.escape(term) + r"(?!\w)", query))
                prefix = len(query) >= 2 and term.startswith(query)
                if exact or contained or prefix:
                    score = (10000 if exact else 1000 if contained else 0) + len(term)
                    matches.append((score, index))
        if matches:
            self.nav.setCurrentRow(max(matches)[1])
        else:
            self.log("Không tìm thấy chức năng: " + query)

    def _refresh_task_status(self):
        records = list(self.jobs.records.values())
        for widget, resource in ((self.cancel_download, "download"), (self.cancel_asr, "asr"),
                                 (self.cancel_batch, "batch"), (self.editor_workspace.cancel_render, "render")):
            widget.setEnabled(any(record.active and record.resource == resource for record in records))
        running = sum(record.state == "running" for record in records)
        queued = sum(record.state == "queued" for record in records)
        cancelling = sum(record.active and record.cancel_requested.is_set() for record in records)
        if running or queued:
            severity = "busy"
            self.session_status.setText(f"●  {running} đang xử lý · {queued} đang chờ" +
                                        (f" · {cancelling} đang hủy" if cancelling else ""))
        elif records:
            failed = sum(record.state == "failed" for record in records)
            cancelled = sum(record.state == "cancelled" for record in records)
            severity = "error" if failed else "warning" if cancelled else "success"
            self.session_status.setText(f"●  {failed} tác vụ lỗi" if failed else
                                        f"●  {cancelled} tác vụ đã hủy" if cancelled else "●  Sẵn sàng")
        else:
            severity = "success"
            self.session_status.setText("●  Sẵn sàng")
        if self.session_status.property("severity") != severity:
            self.session_status.setProperty("severity", severity)
            self.session_status.style().unpolish(self.session_status)
            self.session_status.style().polish(self.session_status)
            self.session_status.update()
        rows = [{"id": record.id, "title": record.title, "status": record.state,
                 "progress": record.progress, "clip": str(record.clip or "")} for record in records]
        self.task_table.set_records(list(reversed(rows)))
        if self._close_phase == ClosePhase.CANCELLING and self.jobs.active_count == 0:
            QTimer.singleShot(0, self.close)

    def _update_task_progress(self, identifier: str):
        record = self.jobs.records.get(identifier)
        if record:
            self.task_table.model.update_record(identifier, {"progress": record.progress})

    def _cancel_selected_task(self):
        row = self.task_table.selected_record()
        if row:
            self.jobs.cancel(row["id"])

    def closeEvent(self, event):
        if self._close_phase == ClosePhase.AWAITING_SAVE:
            event.ignore()
            return
        if self._close_phase == ClosePhase.CANCELLING:
            if self.jobs.active_count:
                event.ignore()
                return
            self._close_phase = ClosePhase.READY
        if self._close_phase == ClosePhase.READY:
            if self.editor_workspace.project_payload() == self._close_snapshot:
                self.publish_controller.search_timer.stop()
                self.editor_workspace._cta_timer.stop()
                self.settings.setValue("window_geometry", self.saveGeometry())
                super().closeEvent(event)
                return
            self._reset_close()  # A completed worker added edits after the decision.
        event.ignore()
        self._close_phase = ClosePhase.AWAITING_SAVE
        snapshot = self.editor_workspace.project_payload()
        self.editor_workspace.confirm_unsaved(lambda: self._continue_close(snapshot), self._reset_close)

    def _reset_close(self):
        self._close_phase = ClosePhase.IDLE
        self._close_snapshot = None
        self.editor_workspace.setEnabled(True)

    def _continue_close(self, snapshot: dict):
        if self.editor_workspace.project_payload() != snapshot:
            self._reset_close()
            QTimer.singleShot(0, self.close)
            return
        self._close_snapshot = snapshot
        if self.jobs.active_count:
            answer = QMessageBox.question(self, "Tác vụ đang hoạt động",
                "Hủy các tác vụ và đóng sau khi xử lý dừng an toàn?",
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No, QMessageBox.StandardButton.No)
            if answer != QMessageBox.StandardButton.Yes:
                self._reset_close()
                return
            self._close_phase = ClosePhase.CANCELLING
            self.editor_workspace.setEnabled(False)
            self.jobs.cancel_all()
        else:
            self._close_phase = ClosePhase.READY
            QTimer.singleShot(0, self.close)

    def _install_shortcuts(self):
        """Keyboard-first access to the primary working surfaces."""
        for key, page in (("Ctrl+1", 1), ("Ctrl+2", 2), ("Ctrl+3", 3),
                          ("Ctrl+4", 7), ("Ctrl+5", 5)):
            shortcut = QShortcut(QKeySequence(key), self)
            shortcut.activated.connect(lambda index=page: self.nav.setCurrentRow(index))
        focus = QShortcut(QKeySequence("Ctrl+L"), self)
        focus.activated.connect(self._focus_download_input)
        search = QShortcut(QKeySequence("Ctrl+K"), self)
        search.activated.connect(self._focus_page_search)

    def _focus_page_search(self):
        self.find_page.setFocus()
        self.find_page.selectAll()

    def _focus_download_input(self):
        self.nav.setCurrentRow(1)
        self.download_urls.setFocus()

    def log(self, msg):
        line = redact(str(msg))[:1500]
        self.logs.appendPlainText(line)
        try:
            write_event("desktop", line)
        except OSError:
            pass

    def job(self, title: str, fn: Task[T], on_done: Callable[[T], object] | None = None,
            on_error: Callable[[str], object] | None = None, *, resource: str = "general",
            on_progress: Callable[[str], object] | None = None, on_cancel: Callable[[], object] | None = None,
            on_partial: Callable[[T], object] | None = None, priority: int = 0, clip=None) -> TaskRecord:
        return self.jobs.submit(title, fn, on_done, on_error, resource=resource,
                                on_progress=on_progress, on_cancel=on_cancel, on_partial=on_partial, priority=priority, clip=clip)

    def alert(self, error):
        self.log("Lỗi đầu vào: " + str(error))
        QMessageBox.warning(self, "Dữ liệu chưa hợp lệ", redact(str(error)))

    def chooser(self, entry: QLineEdit, *, save=False, multi=False, filter="Video (*.mp4 *.mov);;All files (*)"):
        if save:
            chosen, _ = QFileDialog.getSaveFileName(self, "Đường dẫn xuất", entry.text(), filter)
        elif multi:
            paths, _ = QFileDialog.getOpenFileNames(self, "Chọn các tệp", "", filter)
            chosen = "\n".join(paths)
        else:
            chosen, _ = QFileDialog.getOpenFileName(self, "Chọn tệp", "", filter)
        if chosen:
            entry.setText(chosen)

    def build_research(self, layout):
        panel = group("Thư viện từ khóa Trung Quốc (không cần AI)")
        self.research_niche = QComboBox()
        self.research_niche.addItems(list(KEYWORDS))
        panel.layout().addRow("Ngách", self.research_niche)
        keyword_display = paragraph("Từ khóa sẽ xuất hiện tại đây", 105)
        keyword_display.setReadOnly(True)
        panel.layout().addRow("Từ khóa", keyword_display)
        def refresh():
            keyword_display.setPlainText("\n".join(KEYWORDS[self.research_niche.currentText()]))
        self.research_niche.currentTextChanged.connect(refresh)
        refresh()
        layout.addWidget(panel)
        panel2 = group("Chấm điểm cơ hội thủ công · 0–100")
        self.research_scores = []
        for label in ("Hiểu công dụng trong 3 giây", "Tương tác thực", "Hợp sản phẩm affiliate",
                      "Hình ảnh rõ/ít chữ Trung", "Mức độ mới"):
            spin = QSpinBox()
            spin.setRange(0, 100)
            spin.setValue(70)
            self.research_scores.append(spin)
            panel2.layout().addRow(label, spin)
        score_button = QPushButton("Tính điểm cơ hội")
        panel2.layout().addRow(score_button)
        score_button.clicked.connect(lambda: self.log("Điểm cơ hội: " + str(opportunity_score(
            *(spin.value() for spin in self.research_scores))) + "/100 (heuristic, không dự đoán doanh thu)"))
        layout.addWidget(panel2)
        panel3 = group("Nguồn đã lưu trong thư viện")
        self.research_saved = RecordTable((("id", "Mã"), ("niche", "Ngách"), ("score", "Điểm"), ("url", "Nguồn")))
        self.research_saved.view.setColumnWidth(0, 50)
        panel3.layout().addRow(self.research_saved)
        refresh_btn = QPushButton("Làm mới danh sách nguồn")
        refresh_btn.clicked.connect(self.refresh_sources)
        panel3.layout().addRow(refresh_btn)
        layout.addWidget(panel3)

    def refresh_sources(self):
        if self._source_pages is None:
            self._source_pages = SQLPageLoader(self, self.research_saved, "Đọc thư viện nguồn")
        self._source_pages.refresh(lambda offset: self.store.sources(limit=51, offset=offset))

    def build_download(self, layout):
        """Task-first downloader screen: input on left, run configuration on right."""
        heading = QLabel("Tải video Douyin")
        heading.setObjectName("pageTitle")
        layout.addWidget(heading)
        description = QLabel("Dán link Douyin công khai: không cần tự xuất cookie hay đăng nhập. "
                             "Tải được hay không còn tùy quyền truy cập; nếu gặp 403/CAPTCHA, "
                             "ứng dụng dừng và hiển thị lý do.")
        description.setObjectName("pageDescription")
        description.setWordWrap(True)
        layout.addWidget(description)

        row = QWidget()
        columns = QHBoxLayout(row)
        columns.setContentsMargins(0, 5, 0, 0)
        columns.setSpacing(16)

        sources = QGroupBox("01   Nguồn nội dung")
        src = QVBoxLayout(sources)
        src.setSpacing(12)
        self.download_urls = paragraph("Dán các link HTTPS của Douyin, mỗi dòng một link hoặc nguyên đoạn chia sẻ...", 145)
        self.download_urls.setMinimumHeight(145)
        src.addWidget(QLabel("Liên kết video hoặc kênh"))
        src.addWidget(self.download_urls)
        quick_links = QHBoxLayout()
        paste_link = QPushButton("Dán từ clipboard")
        paste_link.clicked.connect(self._paste_download_links)
        quick_links.addWidget(paste_link)
        clear_links = QPushButton("Xóa liên kết")
        clear_links.clicked.connect(self.download_urls.clear)
        quick_links.addWidget(clear_links)
        quick_links.addStretch(1)
        src.addLayout(quick_links)
        self.down_selected_btn = QPushButton("Chỉ lấy video đang mở từ link kênh (?vid)")
        self.down_selected_btn.setToolTip("Dùng video được chọn trong link hồ sơ, không tải cả kênh.")
        self.down_selected_btn.clicked.connect(self.on_download_selected_video)
        self.down_selected_btn.setEnabled(False)
        src.addWidget(self.down_selected_btn)
        self.down_mode = QComboBox()
        self.down_mode.addItem("Tự nhận dạng (khuyên dùng)", "auto")
        self.down_mode.addItem("Chỉ tải video đơn lẻ / danh sách", "batch")
        self.down_mode.addItem("Tải bài đăng của kênh", "channel")
        src.addWidget(QLabel("Loại nguồn"))
        src.addWidget(self.down_mode)
        self.down_detect = QLabel("Dán URL để kiểm tra loại nguồn.")
        self.down_detect.setObjectName("hintText")
        self.down_detect.setWordWrap(True)
        src.addWidget(self.down_detect)
        src.addStretch(1)

        rights = QGroupBox("Quyền sử dụng")
        rights_layout = QVBoxLayout(rights)
        self.check_commercial = QCheckBox("Video được cấp quyền sử dụng thương mại")
        self.check_derivative = QCheckBox("Có quyền chỉnh sửa và đăng lại video")
        rights_layout.addWidget(self.check_commercial)
        rights_layout.addWidget(self.check_derivative)
        rights_help = QLabel("Không yêu cầu tải lên hợp đồng hay giấy tờ cá nhân. "
                             "Bạn tự chịu trách nhiệm tuân thủ quyền sử dụng nội dung và yêu cầu ghi nguồn.")
        rights_help.setWordWrap(True)
        rights_help.setObjectName("hintText")
        rights_layout.addWidget(rights_help)
        src.addWidget(rights)
        columns.addWidget(sources, 3)

        options = QGroupBox("02   Cài đặt tải xuống")
        form = QVBoxLayout(options)
        form.setSpacing(11)
        form.addWidget(QLabel("Thư mục lưu"))
        self.down_folder = field("Thư mục lưu video", str(user_data_dir() / "downloads"))
        form.addWidget(self.down_folder)
        browse = QPushButton("Chọn thư mục")
        browse.clicked.connect(lambda: self._folder(self.down_folder))
        form.addWidget(browse)
        open_downloads = QPushButton("Mở thư mục tải")
        open_downloads.clicked.connect(self.open_download_folder)
        form.addWidget(open_downloads)
        form.addWidget(QLabel("Số video tối đa"))
        self.down_limit = QSpinBox()
        self.down_limit.setRange(0, 5000)
        self.down_limit.setSpecialValueText("Không giới hạn (chỉ nguyên kênh)")
        self.down_limit.setValue(50)
        form.addWidget(self.down_limit)
        form.addWidget(QLabel("Ngách sản phẩm"))
        self.down_niche = QComboBox()
        self.down_niche.addItems(list(KEYWORDS))
        form.addWidget(self.down_niche)
        self.down_engine = QLabel("")
        self.down_engine.setObjectName("hintText")
        self.down_engine.setWordWrap(True)
        form.addWidget(self.down_engine)
        check_engine = QPushButton("Kiểm tra bộ tải · Không cần đăng nhập")
        check_engine.setToolTip("Kiểm tra F2/yt-dlp trên máy, không gửi URL hay cookie lên Douyin")
        check_engine.clicked.connect(self.on_check_download_engines)
        form.addWidget(check_engine)
        form.addStretch(1)
        self.down_progress = QProgressBar()
        self.down_progress.setRange(0, 100)
        self.down_progress.setValue(0)
        self.down_progress.setFormat("Sẵn sàng")
        form.addWidget(self.down_progress)
        self.down_button = QPushButton("↓  Tải nội dung công khai đã được phép")
        self.down_button.setObjectName("primaryAction")
        self.down_button.setMinimumHeight(45)
        self.down_button.clicked.connect(self.on_download)
        form.addWidget(self.down_button)
        self.down_open_studio = QPushButton("▶  Mở video vừa tải trong Studio")
        self.down_open_studio.setEnabled(False)
        self.down_open_studio.setToolTip("Chuyển sang tab chỉnh sửa với các MP4 đã tải trong phiên này")
        self.down_open_studio.clicked.connect(lambda: self.nav.setCurrentRow(2))
        form.addWidget(self.down_open_studio)
        showlog = QPushButton("Xuất nhật ký chẩn đoán (đã che khóa API)")
        showlog.clicked.connect(self.on_export_logs)
        form.addWidget(showlog)
        columns.addWidget(options, 2)
        layout.addWidget(row)

        history = QGroupBox("03   Thư viện tải gần đây")
        history_layout = QVBoxLayout(history)
        self.down_history = RecordTable((("file_path", "Video"), ("url", "Nguồn"),
                                          ("niche", "Ngách"), ("score", "Điểm")), page_size=12)
        history_layout.addWidget(self.down_history)
        layout.addWidget(history)
        self.cancel_download = QPushButton("Hủy tải")
        self.cancel_download.clicked.connect(lambda: self.jobs.cancel_resource("download"))
        layout.addWidget(self.cancel_download)
        self.download_urls.textChanged.connect(self.on_down_urls_change)
        self.down_mode.currentIndexChanged.connect(self.on_down_urls_change)
        self.on_down_urls_change()
        self.refresh_download_history()

    def refresh_download_history(self):
        return self.download_controller.refresh_download_history()

    @ui_action
    def on_down_urls_change(self, *_):
        return self.download_controller.on_down_urls_change(*_)

    @ui_action
    def on_check_download_engines(self):
        return self.download_controller.on_check_download_engines()

    def _paste_download_links(self):
        return self.download_controller._paste_download_links()

    def open_download_folder(self):
        return self.download_controller.open_download_folder()

    @ui_action
    def on_download_selected_video(self):
        return self.download_controller.on_download_selected_video()

    def _folder(self, entry):
        folder = QFileDialog.getExistingDirectory(self, "Chọn thư mục", entry.text())
        if folder:
            entry.setText(folder)

    @ui_action
    def on_download(self):
        return self.download_controller.on_download()

    def build_editor(self, layout):
        """Embed the real playable editor rather than a long FFmpeg settings form."""
        from .editor_workspace import EditorWorkspace
        self.editor_workspace = EditorWorkspace(self)
        layout.addWidget(self.editor_workspace, 1)

    def build_translation(self, layout):
        panel = group("Nhận dạng Trung → SRT · chạy offline với faster-whisper")
        self.stt_file = field("Đường dẫn video có lời nói tiếng Trung")
        self.stt_model = QComboBox()
        self.stt_model.addItems(["tiny", "base", "small", "medium"])
        self.stt_model.setCurrentText("small")
        browse = QPushButton("Chọn video")
        browse.clicked.connect(lambda: self.chooser(self.stt_file))
        panel.layout().addRow("Video", self.stt_file)
        panel.layout().addRow(browse)
        panel.layout().addRow("Model offline", self.stt_model)
        go = QPushButton("TẠO PHỤ ĐỀ TRUNG (.srt)")
        go.clicked.connect(self.on_transcribe)
        panel.layout().addRow(go)
        self.cancel_asr = QPushButton("Hủy nhận dạng")
        self.cancel_asr.clicked.connect(lambda: self.jobs.cancel_resource("asr"))
        panel.layout().addRow(self.cancel_asr)
        layout.addWidget(panel)
        trans = group("Gemini Free API · Dịch phụ đề Trung → Việt")
        self.translate_src = field("File SRT tiếng Trung")
        self.translate_dest = field("File SRT tiếng Việt")
        self.translate_model = field("Model phải có quyền dùng Free Tier", "gemini-3.1-flash-lite")
        self.translate_confirm = QCheckBox("Tôi xác nhận Gemini project đang ở Free Tier và hiểu hạn mức thực tế")
        self.translate_niche = QComboBox()
        self.translate_niche.addItems(["Gia dụng", "Nhà bếp", "Mỹ phẩm"])
        self.translate_niche.currentTextChanged.connect(self.on_load_glossary)
        self.translate_context = paragraph("Ví dụ: video hướng dẫn đồ bếp, đối tượng người xem là sinh viên", 70)
        self.translate_glossary = paragraph("Glossary JSON Trung → Việt", 110)
        self.translate_review = QCheckBox("Hậu kiểm bản dịch bằng lượt Gemini thứ hai (tốn thêm quota)")
        save_terms = QPushButton("LƯU GLOSSARY NGÁCH")
        save_terms.clicked.connect(self.on_save_glossary)
        self.on_load_glossary()
        browse_srt = QPushButton("Chọn SRT nguồn")
        browse_srt.clicked.connect(lambda: self.chooser(self.translate_src, filter="SRT (*.srt)"))
        for label, w in (("Nguồn", self.translate_src), ("", browse_srt), ("Đích", self.translate_dest),
                     ("Model", self.translate_model), ("Ngách", self.translate_niche),
                     ("Glossary JSON", self.translate_glossary), ("", save_terms),
                     ("Ngữ cảnh", self.translate_context), ("", self.translate_review),
                     ("", self.translate_confirm)):
            trans.layout().addRow(label, w)
        btn = QPushButton("DỊCH BẰNG GEMINI (không tự trả phí)")
        btn.clicked.connect(self.on_translate)
        trans.layout().addRow(btn)
        layout.addWidget(trans)
        voice = group("Lồng tiếng · SAPI/pyttsx3 hoặc Piper local")
        self.voice_text = paragraph("Dán lời thoại tiếng Việt (cần Windows cài giọng tiếng Việt)", 100)
        self.voice_dest = field("Đường dẫn WAV đích", str(user_data_dir() / "voice.wav"))
        self.voice_engine = QComboBox()
        self.voice_engine.addItem("Giọng hệ thống (SAPI / pyttsx3)", "system")
        self.voice_engine.addItem("Piper offline (cần model giọng Việt)", "piper")
        self.piper_exe = field("Đường dẫn piper.exe")
        self.piper_model = field("Đường dẫn model Piper .onnx")
        voice.layout().addRow("Engine", self.voice_engine)
        voice.layout().addRow("Piper", self.piper_exe)
        voice.layout().addRow("Model Piper", self.piper_model)
        voice.layout().addRow("Lời thoại", self.voice_text)
        voice.layout().addRow("Xuất", self.voice_dest)
        voice_btn = QPushButton("TẠO GIỌNG ĐỌC VIỆT (.wav)")
        voice_btn.clicked.connect(self.on_voice)
        voice.layout().addRow(voice_btn)
        layout.addWidget(voice)

    @ui_action
    def on_load_glossary(self, *_):
        return self.subtitles_controller.on_load_glossary(*_)

    @ui_action
    def on_save_glossary(self):
        return self.subtitles_controller.on_save_glossary()

    @ui_action
    def on_transcribe(self):
        return self.subtitles_controller.on_transcribe()

    @ui_action
    def on_translate(self):
        return self.subtitles_controller.on_translate()

    @ui_action
    def on_voice(self):
        return self.subtitles_controller.on_voice()

    def build_affiliate(self, layout):
        panel = group("Kho sản phẩm affiliate & chiến dịch theo ngách")
        self.product_name = field("Tên sản phẩm")
        self.product_link = field("https://... (link affiliate chính thức)")
        self.product_niche = QComboBox()
        self.product_niche.addItems(list(KEYWORDS))
        self.product_campaign = field("VD: thu hút người xem / bán sản phẩm / tăng follow")
        for name, widget in (("Sản phẩm", self.product_name), ("Link hoa hồng", self.product_link),
                             ("Ngách", self.product_niche), ("Chiến dịch", self.product_campaign)):
            panel.layout().addRow(name, widget)
        save = QPushButton("LƯU SẢN PHẨM")
        save.clicked.connect(self.on_product)
        panel.layout().addRow(save)
        self.products_view = RecordTable((("id", "Mã"), ("niche", "Ngách"), ("name", "Sản phẩm"),
                                         ("campaign", "Chiến dịch"), ("affiliate_url", "Liên kết")))
        for index, width in enumerate((50, 90, 220, 120, 180)):
            self.products_view.view.setColumnWidth(index, width)
        panel.layout().addRow(self.products_view)
        layout.addWidget(panel)
        metrics = group("Hiệu quả chiến dịch · tính từ số liệu thực nhập")
        self.metric_fields = []
        for name in ("Lượt xem", "Click", "Đơn", "Hoa hồng"):
            spin = QDoubleSpinBox() if name == "Hoa hồng" else QSpinBox()
            spin.setRange(0, 999_999_999)
            self.metric_fields.append(spin)
            metrics.layout().addRow(name, spin)
        calc = QPushButton("TÍNH CTR · CHUYỂN ĐỔI · RPM")
        calc.clicked.connect(self.on_metrics)
        metrics.layout().addRow(calc)
        layout.addWidget(metrics)
        report = group("Báo cáo affiliate CSV theo campaign / video_id / platform")
        self.affiliate_report = field("CSV có campaign, video_id, platform, views, clicks, orders, commission")
        self.affiliate_report.textChanged.connect(self.affiliate_controller.report_path_changed)
        report.layout().addRow("CSV", self.affiliate_report)
        browse = QPushButton("Chọn CSV báo cáo")
        browse.clicked.connect(lambda: self.chooser(self.affiliate_report, filter="CSV (*.csv)"))
        report.layout().addRow(browse)
        run = QPushButton("TỔNG HỢP VIDEO → CLICK → ĐƠN → HOA HỒNG")
        run.clicked.connect(self.on_affiliate_report)
        report.layout().addRow(run)
        self.report_source = QLabel("Chưa có báo cáo đang xem")
        self.report_source.setWordWrap(True)
        report.layout().addRow(self.report_source)
        self.report_status = QLabel("Chưa chọn CSV.")
        self.report_status.setWordWrap(True)
        report.layout().addRow(self.report_status)
        self.report_summary = QLabel("Chưa nhập báo cáo")
        self.report_summary.setWordWrap(True)
        report.layout().addRow(self.report_summary)
        self.report_table = RecordTable((("campaign", "Chiến dịch"), ("video_id", "Video"),
            ("platform", "Nền tảng"), ("views", "Lượt xem"), ("clicks", "Click"),
            ("orders", "Đơn"), ("commission", "Hoa hồng")))
        report.layout().addRow(self.report_table)
        layout.addWidget(report)

    @ui_action
    def on_affiliate_report(self):
        return self.affiliate_controller.on_affiliate_report()

    @ui_action
    def on_product(self):
        return self.affiliate_controller.on_product()

    def refresh_products(self):
        return self.affiliate_controller.refresh_products()

    @ui_action
    def on_metrics(self):
        return self.affiliate_controller.on_metrics()

    def build_publish(self, layout):
        panel = group("Lên lịch qua Postiz · kết nối cloud độc lập (máy tắt vẫn có thể đăng)")
        explanation = QLabel("Chỉ sử dụng các kênh đã OAuth và được Postiz hỗ trợ.\n"
                             "Upload lên cloud trước khi tắt máy; lịch trên máy không tự chạy khi máy tắt.")
        explanation.setWordWrap(True)
        panel.layout().addRow(explanation)
        self.postiz_file = field("Video đã render .mp4")
        browse = QPushButton("Chọn MP4 xuất bản")
        browse.clicked.connect(lambda: self.chooser(self.postiz_file))
        self.postiz_date = QDateTimeEdit()
        self.postiz_date.setCalendarPopup(True)
        self.postiz_date.setDisplayFormat("dd/MM/yyyy HH:mm")
        self.postiz_date.setDateTime(QDateTime.currentDateTime().addDays(1))
        self.postiz_caption = paragraph("Viết CTA có thể dùng trên nền tảng đích, khai báo affiliate và ghi nguồn Douyin", 130)
        self.postiz_integrations = paragraph('Ví dụ: [{"id":"integration-id","provider":"youtube","settings":{"__type":"youtube"}}]', 150)
        get_channels = QPushButton("XEM CÁC KÊNH ĐÃ KẾT NỐI POSTIZ")
        get_channels.clicked.connect(self.on_channels)
        for label, widget in (("Video", self.postiz_file), ("", browse), ("Ngày/giờ máy", self.postiz_date),
                              ("Nội dung/nguồn", self.postiz_caption),
                              ("", get_channels)):
            panel.layout().addRow(label, widget)
        self.channel_settings = ChannelSettings()
        panel.layout().addRow("Kênh và cấu hình", self.channel_settings)
        reload_settings = QPushButton("Nạp lại cấu hình kênh từ Postiz")
        reload_settings.clicked.connect(lambda: self.publish_controller.on_channels(refresh_schema=True))
        panel.layout().addRow(reload_settings)
        self.postiz_advanced = QGroupBox("Cấu hình JSON nâng cao")
        self.postiz_advanced.setCheckable(True)
        self.postiz_advanced.setChecked(False)
        advanced_layout = QVBoxLayout(self.postiz_advanced)
        advanced_layout.addWidget(self.postiz_integrations)
        self.postiz_integrations.hide()
        self.postiz_advanced.toggled.connect(self.postiz_integrations.setVisible)
        panel.layout().addRow(self.postiz_advanced)
        self.postiz_review = QCheckBox("Tôi đã rà soát quyền đăng, nguồn, link affiliate và thông số từng kênh")
        panel.layout().addRow(self.postiz_review)
        self.schedule_button = QPushButton("Xem lại và lên lịch")
        self.schedule_button.setObjectName("primaryAction")
        self.schedule_button.clicked.connect(self.on_schedule)
        panel.layout().addRow(self.schedule_button)
        self.receipt_status = QComboBox()
        for label, value in (("Tất cả lượt gửi", ""), ("Cần đối soát", "unresolved"),
                ("Chưa xác định", "unknown"), ("Đang gửi", "sending"), ("API đã nhận", "accepted"),
                ("Bị từ chối", "rejected"), ("Chưa tạo bài", "not_sent")):
            self.receipt_status.addItem(label, value)
        self.receipt_search = field("Mã submission hoặc phần đầu mã")
        self.receipt_status.currentIndexChanged.connect(lambda: self.publish_controller.refresh_receipts(reset=True))
        self.receipt_search.textChanged.connect(lambda: self.publish_controller.search_timer.start())
        panel.layout().addRow("Lọc lượt gửi", self.receipt_status)
        panel.layout().addRow("Tìm submission", self.receipt_search)
        self.publication_receipts = RecordTable((("id", "Submission"), ("status", "Trạng thái"),
                                                ("provider_ids", "Post ID"), ("scheduled_at", "Lịch"),
                                                ("updated_at", "Cập nhật"), ("error", "Chi tiết")))
        panel.layout().addRow(self.publication_receipts)
        for label, callback in (("Làm mới receipt", self.publish_controller.refresh_receipts),
                                ("Đối soát lượt gửi", self.publish_controller.on_reconcile),
                                ("Xác nhận chưa tạo bài", self.publish_controller.confirm_not_sent)):
            button = QPushButton(label)
            button.clicked.connect(callback)
            panel.layout().addRow(button)
        layout.addWidget(panel)

    def _postiz_credentials(self):
        return self.publish_controller._postiz_credentials()

    @ui_action
    def on_channels(self):
        return self.publish_controller.on_channels()

    @ui_action
    def on_schedule(self):
        return self.publish_controller.on_schedule()

    def build_settings(self, layout):
        resources = group("Tài nguyên xử lý")
        self.cpu_thread_count = QSpinBox()
        self.cpu_thread_count.setRange(1, available_cpus())
        self.cpu_thread_count.setValue(cpu_threads())
        self.cpu_thread_count.setToolTip("Áp dụng cho tác vụ mới. Render và ASR có hàng đợi riêng.")
        self.cpu_thread_count.valueChanged.connect(self._configure_cpu_threads)
        resources.layout().addRow("CPU thread / tác vụ", self.cpu_thread_count)
        layout.addWidget(resources)
        panel = group("API credentials · Windows Credential Manager / keyring")
        self.gemini_secret = QLineEdit()
        self.gemini_secret.setEchoMode(QLineEdit.EchoMode.Password)
        self.gemini_secret.setPlaceholderText("Nhập GEMINI_API_KEY (không commit lên GitHub)")
        save_gemini = QPushButton("Lưu Gemini API key an toàn")
        save_gemini.clicked.connect(lambda: self.on_secret("gemini", self.gemini_secret))
        self.postiz_secret = QLineEdit()
        self.postiz_secret.setEchoMode(QLineEdit.EchoMode.Password)
        self.postiz_secret.setPlaceholderText("Nhập Postiz API key")
        save_postiz = QPushButton("Lưu Postiz API key an toàn")
        save_postiz.clicked.connect(lambda: self.on_secret("postiz", self.postiz_secret))
        self.postiz_base = field("Postiz Public API URL", "https://api.postiz.com")
        panel.layout().addRow("Gemini", self.gemini_secret)
        panel.layout().addRow(save_gemini)
        panel.layout().addRow("Postiz", self.postiz_secret)
        panel.layout().addRow(save_postiz)
        panel.layout().addRow("Postiz URL", self.postiz_base)
        layout.addWidget(panel)
        status = group("Kiểm tra môi trường")
        check = QPushButton("KIỂM TRA FFMPEG / FFPROBE")
        def perform_check():
            for name in ("ffmpeg", "ffprobe"):
                try:
                    self.log(f"{name}: {find_binary(name)}")
                except FileNotFoundError as exc:
                    self.log(str(exc))
        check.clicked.connect(perform_check)
        status.layout().addRow(check)
        ytdlp_check = QPushButton("KIỂM TRA yt-dlp")
        ytdlp_check.clicked.connect(self.on_downloader_check)
        ytdlp_update = QPushButton("CẬP NHẬT yt-dlp CHÍNH THỨC · checksum SHA-256")
        ytdlp_update.clicked.connect(self.on_downloader_update)
        status.layout().addRow(ytdlp_check)
        status.layout().addRow(ytdlp_update)
        ocr_check = QPushButton("KIỂM TRA RAPIDOCR OFFLINE (không tải model)")
        ocr_check.clicked.connect(self.on_ocr_check)
        status.layout().addRow(ocr_check)
        logs_button = QPushButton("XUẤT LOG ĐÃ CHE API KEY")
        logs_button.clicked.connect(self.on_export_logs)
        status.layout().addRow(logs_button)
        private = QPushButton("XÓA dữ liệu tác giả / bằng chứng cũ trong SQLite")
        private.clicked.connect(self.on_scrub_private)
        status.layout().addRow(private)
        status.layout().addRow(QLabel("Thư mục dữ liệu: " + str(user_data_dir())))
        layout.addWidget(status)

    def _configure_cpu_threads(self, value: int):
        configure_threads(value)
        self.settings.setValue("cpu_threads", value)

    @ui_action
    def on_scrub_private(self):
        return self.settings_controller.on_scrub_private()

    @ui_action
    def on_downloader_check(self):
        return self.settings_controller.on_downloader_check()

    @ui_action
    def on_downloader_update(self):
        return self.settings_controller.on_downloader_update()

    @ui_action
    def on_ocr_check(self):
        return self.settings_controller.on_ocr_check()

    @ui_action
    def on_export_logs(self):
        return self.settings_controller.on_export_logs()

    def build_batch_queue(self, layout):
        panel = group("Hàng đợi hàng loạt · CSV/JSON hoặc video tự quay")
        panel.layout().addRow(QLabel("CSV tối thiểu: file, original_url, commercial, derivative.\n"
                                    "Không yêu cầu tác giả, hợp đồng, ngày hết hạn."))
        self.batch_manifest = field("Đường dẫn CSV/JSON")
        self.local_folder = field("Thư mục video local đã có quyền sử dụng")
        self.local_rights = QCheckBox("Tôi có quyền chỉnh sửa và khai thác thương mại những video này")
        browse = QPushButton("Chọn manifest CSV/JSON")
        browse.clicked.connect(lambda: self.chooser(self.batch_manifest,
                              filter="Manifest (*.csv *.json);;All files (*)"))
        self.batch_out = field("Thư mục xuất video", str(user_data_dir() / "exports"))
        folder_btn = QPushButton("Chọn thư mục xuất")
        folder_btn.clicked.connect(lambda: self._folder(self.batch_out))
        for label, w in (("Danh sách", self.batch_manifest), ("", browse),
                         ("Video local", self.local_folder), ("", self.local_rights),
                         ("Xuất", self.batch_out), ("", folder_btn)):
            panel.layout().addRow(label, w)
        self.local_manifest_button = QPushButton("TẠO MANIFEST TỪ THƯ MỤC")
        self.local_manifest_button.clicked.connect(self.on_local_manifest)
        panel.layout().addRow(self.local_manifest_button)
        self.enqueue_manifest_button = QPushButton("THÊM HÀNG ĐỢI (CHỐNG TRÙNG)")
        self.enqueue_manifest_button.clicked.connect(self.on_enqueue_manifest)
        panel.layout().addRow(self.enqueue_manifest_button)
        self.manifest_progress = QProgressBar()
        self.manifest_progress.setVisible(False)
        panel.layout().addRow(self.manifest_progress)
        self.manifest_cancel = QPushButton("Hủy đọc manifest")
        self.manifest_cancel.setEnabled(False)
        self.manifest_cancel.clicked.connect(self.batch_controller.cancel_manifest)
        panel.layout().addRow(self.manifest_cancel)
        for title, callback in (
            ("CHẠY HÀNG ĐỢI", self.on_batch_run),
            ("Thử lại các tác vụ lỗi", self.on_batch_retry),
            ("Khôi phục các tác vụ bị ngắt", self.on_batch_recover),
            ("Làm mới", self.refresh_batch),
        ):
            button = QPushButton(title)
            button.clicked.connect(callback)
            if callback == self.on_batch_run:
                self.batch_run = button
            panel.layout().addRow(button)
        self.cancel_batch = QPushButton("Hủy batch")
        self.cancel_batch.clicked.connect(lambda: self.jobs.cancel_resource("batch"))
        panel.layout().addRow(self.cancel_batch)
        self.batch_status = QComboBox()
        for label, value in (("Tất cả", ""), ("Đang chờ", "pending"), ("Đang xử lý", "running"),
                             ("Thành công", "done"), ("Lỗi", "failed")):
            self.batch_status.addItem(label, value)
        self.batch_status.currentIndexChanged.connect(lambda: self.batch_controller.refresh_batch(reset=True))
        panel.layout().addRow("Lọc trạng thái", self.batch_status)
        self.batch_summary = QLabel("Chưa tải số liệu hàng đợi")
        self.batch_summary.setWordWrap(True)
        panel.layout().addRow(self.batch_summary)
        self.batch_view = RecordTable((("id", "Job"), ("source_file", "Clip"), ("status", "Trạng thái"),
            ("attempts", "Lượt thử"), ("result_path", "Kết quả"), ("error", "Chi tiết")))
        panel.layout().addRow(self.batch_view)
        retry_selected = QPushButton("Thử lại tác vụ đã chọn")
        retry_selected.clicked.connect(self.batch_controller.retry_selected)
        panel.layout().addRow(retry_selected)
        layout.addWidget(panel)

    @ui_action
    def on_local_manifest(self):
        return self.batch_controller.on_local_manifest()

    def refresh_batch(self):
        return self.batch_controller.refresh_batch()

    @ui_action
    def on_enqueue_manifest(self):
        return self.batch_controller.on_enqueue_manifest()

    @ui_action
    def on_batch_run(self):
        return self.batch_controller.on_batch_run()

    @ui_action
    def on_batch_retry(self):
        return self.batch_controller.on_batch_retry()

    @ui_action
    def on_batch_recover(self):
        return self.batch_controller.on_batch_recover()

    def build_delivery_check(self, layout):
        panel = group("Kiểm tra kỹ thuật video trước khi lên lịch")
        self.delivery_file = field("Chọn video đã render để kiểm tra kỹ thuật")
        browse = QPushButton("Chọn MP4")
        browse.clicked.connect(lambda: self.chooser(self.delivery_file))
        self.delivery_platform = QComboBox()
        for key, item in DESTINATIONS.items():
            self.delivery_platform.addItem(item.label, key)
        self.delivery_credit = paragraph("Dán mô tả có nguồn video và công khai affiliate", 115)
        self.delivery_result = paragraph("Chưa kiểm tra", 210)
        self.delivery_result.setReadOnly(True)
        for label, widget in (("Video", self.delivery_file), ("", browse),
                              ("Nền tảng", self.delivery_platform),
                              ("Mô tả", self.delivery_credit),
                              ("Kết quả", self.delivery_result)):
            panel.layout().addRow(label, widget)
        run = QPushButton("KIỂM TRA VIDEO / CTA / NGUỒN")
        run.clicked.connect(self.on_delivery_check)
        panel.layout().addRow(run)
        layout.addWidget(panel)

    @ui_action
    def on_delivery_check(self):
        return self.delivery_controller.on_delivery_check()

    @ui_action
    def on_secret(self, key, field):
        return self.settings_controller.on_secret(key, field)


def launch():
    import sys
    app = QApplication(sys.argv)
    app.setApplicationName("Douyinhehe Pro")
    win = MainWindow()
    win.show()
    sys.exit(app.exec())
