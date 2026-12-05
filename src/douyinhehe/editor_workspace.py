"""A practical local video editor: playable media, trim controls, masks and real FFmpeg exports.

The UI controls actual files on disk.  FFmpeg renders in a background worker,
then ffprobe validates the output.  Editing never overwrites the source.
"""
from __future__ import annotations

import hashlib
import re
import tempfile
from dataclasses import replace
from concurrent.futures import CancelledError
from pathlib import Path
from typing import Callable, TYPE_CHECKING

if TYPE_CHECKING:
    from .view_contracts import DesktopView

from PySide6.QtCore import Qt, QUrl, QSignalBlocker, QTimer
from PySide6.QtGui import QDesktopServices, QImage, QPixmap
from PySide6.QtWidgets import (
    QCheckBox, QComboBox, QDoubleSpinBox, QFileDialog, QFormLayout, QFrame,
    QGroupBox, QHBoxLayout, QLabel, QLineEdit, QListWidget, QListWidgetItem,
    QMessageBox, QProgressBar, QPushButton, QSlider, QSplitter,
    QScrollArea, QStackedWidget, QTabWidget, QVBoxLayout, QWidget,
)

try:
    from PySide6.QtMultimedia import QAudioOutput, QMediaPlayer
    from PySide6.QtMultimediaWidgets import QVideoWidget
    MULTIMEDIA_AVAILABLE = True
except ImportError:
    MULTIMEDIA_AVAILABLE = False

from .projects import load_project, save_project, state_to_dict, ProjectVersions
from .requests import LatestRequest
from .assets import AssetRef
from .core import user_data_dir
from .editor_ops import (ClipEditState, clip_duration, safe_output_path, preview_preset,
                         preset_from_editor_state, seconds_label, FrameContext, ExportResult, ExportFailure)
from .tasks import ErrorHandling, Progress, TaskCancelled, check_cancelled
from .logging_support import redact
from .media import EditPreset, probe_video, render_video
from .media import _overlay_image
from .overlay_layout import layout_cta
from .studio_engine import extract_preview_frame, suggest_chinese_regions
from .studio_ui import MaskCanvas
from .subtitle_qc import audit_srt


VIDEO_EXTENSIONS = {".mp4", ".mov", ".mkv", ".m4v", ".webm"}
OUTPUT_FORMATS = (
    ("Dọc · 9:16 · 720p (máy yếu)", 720, 1280),
    ("Dọc · 9:16 · 1080p", 1080, 1920),
    ("Ngang · 16:9 · 720p", 1280, 720),
    ("Vuông · 1:1 · 720p", 720, 720),
)


class EditorWorkspace(QWidget):
    """A compact, task-first video editor, hosted within the existing app shell."""

    def __init__(self, owner: DesktopView):
        super().__init__(owner.dialog_parent)
        self.owner = owner
        self.setObjectName("editorWorkspace")
        self.source: Path | None = None
        self.sources: list[Path] = []
        self.source_duration = 0.0
        self._duration_ms = 0
        self._dragging = False
        self._busy = False
        self._cta_valid = True
        self._library_count = 0
        self._frame: Path | None = None
        self._frame_context: FrameContext | None = None
        self._last_export: Path | None = None
        self._source_generation = 0
        self._frame_generation = 0
        self._clip_states: dict[Path, ClipEditState] = {}
        self._clip_tokens: dict[Path, object] = {}
        self._asset_versions: dict[tuple[Path, str], int] = {}
        self._playback_offset = 0.0
        self._build()
        self._default_edit_state = self._capture_edit_state()
        self.setAcceptDrops(True)
        self._project_path: Path | None = None
        self.project_versions = ProjectVersions(self.project_payload())
        self._saving_project = False
        self._project_open = LatestRequest()
        self._switch_name: str | None = None
        self.output_size_combo.currentIndexChanged.connect(self._geometry_changed)
        self.fit.currentIndexChanged.connect(self._geometry_changed)
        geometry_note = "Đổi khung hoặc kiểu căn ảnh sẽ xóa vùng che hiện tại. Nạp lại khung trước khi khoanh vùng."
        self.output_size_combo.setToolTip(geometry_note)
        self.fit.setToolTip(geometry_note)
        self._cta_timer = QTimer(self)
        self._cta_timer.setSingleShot(True)
        self._cta_timer.setInterval(150)
        self._cta_timer.timeout.connect(self._update_cta_preview)
        self.cta.textChanged.connect(lambda: self._cta_timer.start())
        self.output_size_combo.currentIndexChanged.connect(lambda: self._cta_timer.start())
        self._update_cta_preview()

    def _build(self):
        main = QVBoxLayout(self)
        main.setSpacing(10)
        main.setContentsMargins(0, 0, 0, 0)

        header = QHBoxLayout()
        title = QLabel("Studio biên tập video")
        title.setObjectName("pageTitle")
        header.addWidget(title)
        header.addStretch()
        self.add_button = QPushButton("＋ Nhập video")
        self.add_button.clicked.connect(self.choose_files)
        self.add_button.setToolTip("Nhập MP4, MOV, MKV, M4V hoặc WebM để chỉnh sửa cục bộ")
        header.addWidget(self.add_button)
        self.preview_button = QPushButton("▶ Xem thử")
        self.preview_button.clicked.connect(self.render_preview)
        self.preview_button.setToolTip("Render 5 giây thật bằng FFmpeg trước khi xuất")
        header.addWidget(self.preview_button)
        self.export_one_button = QPushButton("Xuất clip")
        self.export_one_button.setObjectName("primaryAction")
        self.export_one_button.clicked.connect(lambda: self.export(batch=False))
        self.export_one_button.setToolTip("Xuất clip mới; không thay đổi bản gốc")
        header.addWidget(self.export_one_button)
        main.addLayout(header)

        hint = QLabel("Chọn clip, đặt điểm cắt và xem thử trước khi xuất.")
        hint.setObjectName("hintText")
        hint.setWordWrap(True)
        main.addWidget(hint)
        self.project_state_label = QLabel("Project chưa lưu")
        self.project_state_label.setObjectName("hintText")
        self.project_state_label.setWordWrap(True)
        main.addWidget(self.project_state_label)

        splitter = QSplitter(Qt.Orientation.Horizontal)
        splitter.setChildrenCollapsible(False)

        left = QWidget()
        left_box = QVBoxLayout(left)
        left_box.setContentsMargins(0, 0, 7, 0)
        left_box.setSpacing(7)
        self.library_splitter = QSplitter(Qt.Orientation.Vertical)
        self.library_splitter.setChildrenCollapsible(False)
        left_box.addWidget(self.library_splitter)
        library_panel = QWidget()
        left_box = QVBoxLayout(library_panel)
        left_box.setContentsMargins(0, 0, 0, 0)
        left_box.setSpacing(7)
        library_row = QHBoxLayout()
        library_row.addWidget(QLabel("THƯ VIỆN VIDEO"))
        library_row.addStretch(1)
        self.clip_count_label = QLabel("0 clip")
        self.clip_count_label.setObjectName("hintText")
        library_row.addWidget(self.clip_count_label)
        left_box.addLayout(library_row)
        self.clip_list = QListWidget()
        self.clip_list.setObjectName("clipLibrary")
        self.clip_list.setMinimumWidth(180)
        self.clip_list.setMinimumHeight(64)
        self.clip_list.setToolTip("Kéo thanh phân chia phía dưới để mở rộng danh sách clip.")
        self.clip_list.currentItemChanged.connect(self.select_clip)
        left_box.addWidget(self.clip_list, 1)
        clip_actions = QHBoxLayout()
        self.remove_button = QPushButton("Bỏ clip")
        self.remove_button.clicked.connect(self.remove_clip)
        clip_actions.addWidget(self.remove_button)
        self.clear_button = QPushButton("Xóa")
        self.clear_button.clicked.connect(self.clear_clips)
        clip_actions.addWidget(self.clear_button)
        self.save_project_button = QPushButton("Lưu project")
        self.save_project_button.clicked.connect(self.save_project)
        self.save_project_button.setToolTip("Lưu thiết lập và đường dẫn media. Giữ các file nguồn để mở lại project.")
        clip_actions.addWidget(self.save_project_button)
        self.open_project_button = QPushButton("Mở project")
        self.open_project_button.clicked.connect(self.open_project)
        clip_actions.addWidget(self.open_project_button)
        left_box.addLayout(clip_actions)
        self.library_splitter.addWidget(library_panel)
        preview_panel = QWidget()
        self.library_splitter.addWidget(preview_panel)
        self.library_splitter.setStretchFactor(0, 0)
        self.library_splitter.setStretchFactor(1, 1)
        self.library_splitter.setSizes([150, 450])
        left_box = QVBoxLayout(preview_panel)
        left_box.setContentsMargins(0, 0, 0, 0)
        left_box.setSpacing(7)

        self.preview_stack = QStackedWidget()
        self.preview_stack.setMinimumHeight(100)
        self.canvas = MaskCanvas()
        self.canvas.setMinimumSize(160, 100)
        self.player: QMediaPlayer | None
        if MULTIMEDIA_AVAILABLE:
            self.player = QMediaPlayer(self)
            self.audio_output = QAudioOutput(self)
            self.player.setAudioOutput(self.audio_output)
            self.audio_output.setVolume(0.6)
            self.video_widget = QVideoWidget()
            self.player.setVideoOutput(self.video_widget)
            self.player.positionChanged.connect(self._position_changed)
            self.player.durationChanged.connect(self._duration_changed)
            self.player.errorOccurred.connect(self._player_error)
            self.preview_stack.addWidget(self.video_widget)
            self.preview_stack.addWidget(self.canvas)
        else:
            self.player = None
            self.video_widget = QLabel("Phát trực tiếp cần Qt Multimedia.\nVẫn có thể xem khung, chỉnh sửa và xuất bằng FFmpeg.")
            self.video_widget.setAlignment(Qt.AlignmentFlag.AlignCenter)
            self.video_widget.setWordWrap(True)
            self.preview_stack.addWidget(self.video_widget)
            self.preview_stack.addWidget(self.canvas)
        left_box.addWidget(self.preview_stack, 1)

        playback = QHBoxLayout()
        self.play_button = QPushButton("▶ Phát")
        self.play_button.clicked.connect(self.play_pause)
        playback.addWidget(self.play_button)
        restore = QPushButton("↩ Clip gốc")
        restore.clicked.connect(self.restore_original)
        playback.addWidget(restore)
        self.time_label = QLabel("00:00 / 00:00")
        playback.addWidget(self.time_label)
        self.seek = QSlider(Qt.Orientation.Horizontal)
        self.seek.setRange(0, 1000)
        self.seek.sliderPressed.connect(self._start_scrub)
        self.seek.sliderReleased.connect(self._end_scrub)
        playback.addWidget(self.seek, 1)
        left_box.addLayout(playback)

        trim_controls = QHBoxLayout()
        mark_in = QPushButton("⌞ Điểm vào")
        mark_in.clicked.connect(lambda: self.trim_start.setValue(self.current_seconds()))
        trim_controls.addWidget(mark_in)
        mark_out = QPushButton("⌝ Điểm ra")
        mark_out.clicked.connect(lambda: self.trim_end.setValue(self.current_seconds()))
        trim_controls.addWidget(mark_out)
        mask_button = QPushButton("▧ Vùng che")
        mask_button.clicked.connect(self.show_mask_frame)
        trim_controls.addWidget(mask_button)
        left_box.addLayout(trim_controls)

        self.clip_details = QLabel("Chưa mở video. Nhấn “Nhập video” hoặc kéo thả file vào cửa sổ.")
        self.clip_details.setObjectName("hintText")
        self.clip_details.setWordWrap(True)
        left_box.addWidget(self.clip_details)
        splitter.addWidget(left)

        right = QWidget()
        right_box = QVBoxLayout(right)
        right_box.setContentsMargins(7, 0, 0, 0)
        self.inspector = QTabWidget()
        right_box.addWidget(self.inspector)
        self._build_picture_tab()
        self._build_mask_tab()
        self._build_text_tab()
        self._build_export_tab()
        splitter.addWidget(right)
        splitter.setStretchFactor(0, 6)
        splitter.setStretchFactor(1, 4)
        splitter.setSizes([630, 420])
        main.addWidget(splitter, 1)

        footer = QHBoxLayout()
        self.status_label = QLabel("Sẵn sàng. Chưa có file nào được chỉnh sửa.")
        self.status_label.setObjectName("hintText")
        self.status_label.setWordWrap(True)
        footer.addWidget(self.status_label, 1)
        self.busy_bar = QProgressBar()
        self.busy_bar.setMaximumWidth(175)
        self.busy_bar.setRange(0, 100)
        self.busy_bar.setValue(0)
        self.busy_bar.hide()
        footer.addWidget(self.busy_bar)
        self.cancel_render = QPushButton("Hủy xử lý")
        self.cancel_render.setEnabled(False)
        self.cancel_render.clicked.connect(lambda: self.owner.jobs.cancel_resource("render"))
        footer.addWidget(self.cancel_render)
        self.open_output_button = QPushButton("Mở MP4 đã xuất")
        self.open_output_button.setEnabled(False)
        self.open_output_button.clicked.connect(self.open_output)
        footer.addWidget(self.open_output_button)
        main.addLayout(footer)
        self._refresh_enabled()

    def _add_inspector_tab(self, widget: QWidget, title: str):
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.viewport().setObjectName("pageViewport")
        widget.setObjectName("pageContent")
        scroll.setFrameShape(QFrame.Shape.NoFrame)
        scroll.setWidget(widget)
        self.inspector.addTab(scroll, title)

    @staticmethod
    def _spin(minimum: float, maximum: float, step: float, value: float = 0) -> QDoubleSpinBox:
        spin = QDoubleSpinBox()
        spin.setRange(minimum, maximum)
        spin.setDecimals(2)
        spin.setSingleStep(step)
        spin.setValue(value)
        return spin

    def _build_picture_tab(self):
        tab = QWidget()
        form = QFormLayout(tab)
        form.setRowWrapPolicy(QFormLayout.RowWrapPolicy.WrapLongRows)
        form.setVerticalSpacing(12)
        self.output_size_combo = QComboBox()
        for name, w, h in OUTPUT_FORMATS:
            self.output_size_combo.addItem(name, (w, h))
        form.addRow("Khung đầu ra", self.output_size_combo)
        self.fit = QComboBox()
        self.fit.addItem("Cắt vừa khung", "crop")
        self.fit.addItem("Giữ toàn cảnh, viền đen", "pad")
        self.fit.addItem("Nền mờ", "blur")
        form.addRow("Hiển thị", self.fit)
        self.brightness = self._spin(-0.5, 0.5, .05)
        self.contrast = self._spin(.5, 2.0, .1, 1)
        self.saturation = self._spin(0, 2.0, .1, 1)
        form.addRow("Độ sáng", self.brightness)
        form.addRow("Tương phản", self.contrast)
        form.addRow("Bão hòa", self.saturation)
        self.trim_start = self._spin(0, 36000, .25)
        self.trim_end = self._spin(0, 36000, .25)
        self.trim_end.setSpecialValueText("Đến hết")
        form.addRow("Cắt từ (giây)", self.trim_start)
        form.addRow("Cắt đến (giây)", self.trim_end)
        reset = QPushButton("Đặt lại màu và điểm cắt")
        reset.clicked.connect(self.reset_picture)
        form.addRow(reset)
        self._add_inspector_tab(tab, "Khung")

    def _build_mask_tab(self):
        tab = QWidget()
        form = QVBoxLayout(tab)
        note = QLabel("Tạm dừng video, chọn “Khoanh vùng che” rồi kéo chuột trên khung hình. "
                      "Những vùng đã chọn được áp dụng vào video xuất.")
        note.setWordWrap(True)
        note.setObjectName("hintText")
        form.addWidget(note)
        self.mask_type = QComboBox()
        self.mask_type.addItem("Làm mờ vùng chọn", "blur")
        self.mask_type.addItem("Che kín vùng chọn", "solid")
        form.addWidget(self.mask_type)
        capture = QPushButton("Khoanh vùng trên khung đang xem")
        capture.clicked.connect(self.show_mask_frame)
        form.addWidget(capture)
        ocr = QPushButton("Tự nhận diện chữ Trung tại khung này")
        ocr.clicked.connect(self.detect_subtitles)
        form.addWidget(ocr)
        clear = QPushButton("Xóa tất cả vùng che")
        clear.clicked.connect(self.canvas.clear_regions)
        form.addWidget(clear)
        return_play = QPushButton("↩ Quay về trình phát")
        return_play.clicked.connect(lambda: self.preview_stack.setCurrentIndex(0))
        form.addWidget(return_play)
        form.addStretch(1)
        self._add_inspector_tab(tab, "Che")

    def _build_text_tab(self):
        tab = QWidget()
        form = QFormLayout(tab)
        form.setRowWrapPolicy(QFormLayout.RowWrapPolicy.WrapLongRows)
        form.setVerticalSpacing(11)
        self.cta = QLineEdit()
        self.cta.setPlaceholderText("Không nhập thì không thêm chữ quảng bá")
        form.addRow("CTA trên video", self.cta)
        self.cta_feedback = QLabel("0/140 ký tự")
        self.cta_feedback.setObjectName("ctaFeedback")
        self.cta_feedback.setWordWrap(True)
        form.addRow(self.cta_feedback)
        self.cta_preview = QLabel()
        self.cta_preview.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.cta_preview.setMaximumHeight(140)
        self.cta_preview.setToolTip("Vùng chữ phóng to; cùng font và xuống dòng với bản xuất.")
        form.addRow(self.cta_preview)
        self.source_url = QLineEdit()
        self.source_url.setPlaceholderText("URL gốc (tùy chọn), không lưu giấy tờ cá nhân")
        form.addRow("Nguồn", self.source_url)
        self.subtitle = QLineEdit()
        subrow = QHBoxLayout()
        subrow.addWidget(self.subtitle)
        subbrowse = QPushButton("SRT…")
        subbrowse.clicked.connect(lambda: self._choose_optional(self.subtitle, "Phụ đề (*.srt)"))
        subrow.addWidget(subbrowse)
        form.addRow("Phụ đề", subrow)
        self.voice = QLineEdit()
        self.subtitle.textEdited.connect(lambda: self._invalidate_asset_request("subtitle"))
        self.voice.textEdited.connect(lambda: self._invalidate_asset_request("voice"))
        voicerow = QHBoxLayout()
        voicerow.addWidget(self.voice)
        voicebrowse = QPushButton("Audio…")
        voicebrowse.clicked.connect(lambda: self._choose_optional(self.voice, "Âm thanh (*.wav *.mp3 *.m4a)"))
        voicerow.addWidget(voicebrowse)
        form.addRow("Thuyết minh", voicerow)
        self._add_inspector_tab(tab, "Chữ/âm")

    def _build_export_tab(self):
        tab = QWidget()
        form = QVBoxLayout(tab)
        form.addWidget(QLabel("THƯ MỤC ĐÍCH"))
        browse_row = QHBoxLayout()
        self.output_folder = QLineEdit(str(user_data_dir() / "exports"))
        browse_row.addWidget(self.output_folder, 1)
        chooser = QPushButton("Chọn…")
        chooser.clicked.connect(self.choose_output_folder)
        browse_row.addWidget(chooser)
        form.addLayout(browse_row)
        self.rights = QCheckBox("Tôi có quyền biên tập và sử dụng những clip này")
        form.addWidget(self.rights)
        form.addWidget(QLabel("Bản xuất dùng H.264/AAC; file gốc luôn được giữ nguyên."))
        note = QLabel("“Xuất tất cả” giữ thông số cắt, màu, chữ và vùng che riêng từng clip. "
                      "Hãy mở và xem thử từng clip trước khi xuất hàng loạt.")
        note.setObjectName("hintText")
        note.setWordWrap(True)
        form.addWidget(note)
        self.export_all_button = QPushButton("Xuất toàn bộ clip trong danh sách")
        self.export_all_button.setObjectName("primaryAction")
        self.export_all_button.clicked.connect(lambda: self.export(batch=True))
        form.addWidget(self.export_all_button)
        form.addStretch(1)
        self._add_inspector_tab(tab, "Xuất")

    def project_payload(self) -> dict:
        states = dict(self._clip_states)
        if self.source is not None:
            states[self.source] = self._capture_edit_state()
        return {"clips": [{"path": str(path), "state": state_to_dict(states.get(path, self._default_edit_state))}
                          for path in self.sources], "output_folder": self.output_folder.text()}

    @property
    def is_dirty(self) -> bool:
        return self.project_versions.capture(self.project_payload()).payload != self.project_versions.saved.payload

    def mark_saved(self):
        snapshot = self.project_versions.capture(self.project_payload())
        self.project_versions.finish_save(snapshot)

    def save_project(self, *, on_saved: Callable[[], None] | None = None,
                     on_aborted: Callable[[], None] | None = None) -> bool:
        if self._saving_project:
            if on_aborted:
                on_aborted()
            return False
        path = self._project_path
        if path is None:
            raw, _ = QFileDialog.getSaveFileName(self, "Lưu project", "", "Douyinhehe project (*.dhproject.json)")
            if not raw:
                if on_aborted:
                    on_aborted()
                return False
            path = Path(raw)
            if not path.suffix:
                path = path.with_suffix(".dhproject.json")
        try:
            payload = self.project_payload()
        except Exception as exc:
            self.owner.alert(exc)
            if on_aborted:
                on_aborted()
            return False
        snapshot = self.project_versions.begin_save(payload)
        self._saving_project = True
        suffix = f" để chuyển sang {self._switch_name}" if self._switch_name else ""
        self.project_state_label.setText(f"Đang lưu {path.name}{suffix}… Có thể tiếp tục chỉnh sửa.")
        self.save_project_button.setEnabled(False)
        self.open_project_button.setEnabled(False)

        def finish():
            self._saving_project = False
            self.save_project_button.setEnabled(True)
            self.open_project_button.setEnabled(True)

        def done(_result: None):
            finish()
            self._project_path = path
            self.project_versions.finish_save(snapshot)
            self.project_state_label.setText(f"Đã lưu {path.name}" + (" · còn chỉnh sửa mới chưa lưu." if self.is_dirty else "."))
            self.status_label.setText("Đã lưu project " + path.name)
            if on_saved:
                QTimer.singleShot(0, on_saved)

        def aborted():
            finish()
            self.project_versions.abort_save(snapshot)
            self.project_state_label.setText("Chưa lưu được project; chỉnh sửa vẫn được giữ.")
            if on_aborted:
                on_aborted()

        self.owner.job("Lưu project", lambda report: save_project(path, snapshot.payload), done,
                       lambda error: aborted(), on_cancel=aborted)
        return True

    def confirm_unsaved(self, on_accept: Callable[[], None], on_cancel: Callable[[], None] | None = None) -> None:
        decision = self.project_versions.capture(self.project_payload())
        if not self.is_dirty:
            on_accept()
            return
        answer = QMessageBox.question(self, "Project chưa lưu", "Lưu các chỉnh sửa trước khi tiếp tục?",
            QMessageBox.StandardButton.Save | QMessageBox.StandardButton.Discard | QMessageBox.StandardButton.Cancel,
            QMessageBox.StandardButton.Cancel)
        if answer == QMessageBox.StandardButton.Save:
            def saved():
                if self.is_dirty:
                    self.project_state_label.setText("Có chỉnh sửa mới sau snapshot vừa lưu. Cần lưu hoặc xác nhận trước khi chuyển.")
                    self.confirm_unsaved(on_accept, on_cancel)
                else:
                    on_accept()
            self.save_project(on_saved=saved, on_aborted=on_cancel)
        elif answer == QMessageBox.StandardButton.Discard:
            if self.project_payload() != decision.payload:
                self.confirm_unsaved(on_accept, on_cancel)
            else:
                on_accept()
        elif on_cancel:
            on_cancel()

    def open_project(self):
        if self._saving_project:
            return
        raw, _ = QFileDialog.getOpenFileName(self, "Mở project", "", "Douyinhehe project (*.dhproject.json *.json)")
        if not raw:
            return
        path = Path(raw)
        token = self._project_open.begin(self.owner.jobs.cancel)
        self._switch_name = path.name
        self.project_state_label.setText(f"Đang đọc project {path.name}… Chỉnh sửa hiện tại vẫn được giữ.")

        def aborted():
            if self._project_open.current(token):
                self._switch_name = None
                self.project_state_label.setText("Đã dừng chuyển project; chỉnh sửa hiện tại được giữ.")

        def done(project):
            if not self._project_open.current(token):
                return
            self.project_state_label.setText(f"Đang chuyển sang {path.name} · chờ lưu/xác nhận.")
            self.confirm_unsaved(lambda: apply_project(project), aborted)

        def apply_project(project):
            if not self._project_open.current(token):
                return
            self.clear_clips()
            self._clip_states = dict(project["clips"])
            self.import_files([source for source, state in project["clips"]])
            if project["output_folder"]:
                self.output_folder.setText(project["output_folder"])
            self._project_path = path
            self.mark_saved()
            self._switch_name = None
            self.project_state_label.setText("Đang xem project " + path.name)
            self.status_label.setText("Đã mở project " + path.name)

        def task(_progress):
            try:
                result = load_project(path)
            except Exception:
                check_cancelled()
                raise
            check_cancelled()
            return result

        def error(message: str) -> ErrorHandling:
            if self._project_open.current(token):
                aborted()
                self.owner.alert(message)
            return ErrorHandling.HANDLED

        record = self.owner.job("Mở project", task, done, error, on_cancel=aborted)
        self._project_open.attach(token, record)

    def choose_files(self):
        paths, _ = QFileDialog.getOpenFileNames(
            self, "Chọn video để biên tập", "", "Video (*.mp4 *.mov *.mkv *.webm *.m4v)"
        )
        self.import_files(paths)

    def import_files(self, paths):
        for raw in paths:
            file = Path(raw).expanduser().resolve()
            if not file.is_file() or file.suffix.lower() not in VIDEO_EXTENSIONS:
                continue
            if file not in self.sources:
                self.sources.append(file)
                self._clip_tokens[file] = object()
                item = QListWidgetItem(file.name)
                item.setToolTip(str(file))
                item.setData(Qt.ItemDataRole.UserRole, str(file))
                self.clip_list.addItem(item)
        if self.sources and self.clip_list.currentRow() < 0:
            self.clip_list.setCurrentRow(0)
        self._refresh_enabled()

    def generated_file_target(self) -> tuple[Path, object] | None:
        if self.source is None:
            return None
        return self.source, self._clip_tokens[self.source]

    def _invalidate_asset_request(self, kind: str):
        if self.source is not None:
            key = (self.source, kind)
            self._asset_versions[key] = self._asset_versions.get(key, 0) + 1

    def next_asset_version(self, target: tuple[Path, object] | None, kind: str) -> int:
        if target is None or self._clip_tokens.get(target[0]) is not target[1]:
            return 1
        state = self._capture_edit_state() if self.source == target[0] else self._clip_states.get(target[0])
        asset = getattr(state, kind + "_asset", None) if state else None
        key = (target[0], kind)
        version = max(self._asset_versions.get(key, 0), asset.version if asset else 0) + 1
        self._asset_versions[key] = version
        return version

    def attach_generated_file(self, target: tuple[Path, object] | None, path: Path | AssetRef, kind: str) -> None:
        """Apply a worker result to the clip selected when the task was submitted."""
        if kind not in {"subtitle", "voice"}:
            raise ValueError("Unsupported generated file kind")
        if target is None:
            return
        asset = path if isinstance(path, AssetRef) else None
        actual_path = path.path if isinstance(path, AssetRef) else path
        source, token = target
        if self._clip_tokens.get(source) is not token:
            return
        if asset and asset.version != self._asset_versions.get((source, kind), asset.version):
            return
        state = self._capture_edit_state() if self.source == source else self._clip_states.get(source, self._default_edit_state)
        self._clip_states[source] = (replace(state, subtitle=str(actual_path), subtitle_asset=asset)
                                     if kind == "subtitle" else replace(state, voice=str(actual_path), voice_asset=asset))
        if self.source == source:
            getattr(self, kind).setText(str(actual_path))


    def _capture_edit_state(self) -> ClipEditState:
        saved = self._clip_states.get(self.source) if self.source else None
        subtitle_asset = saved.subtitle_asset if saved and saved.subtitle == self.subtitle.text() else None
        voice_asset = saved.voice_asset if saved and saved.voice == self.voice.text() else None
        return ClipEditState(
            output_size=tuple(self.output_size_combo.currentData()),
            fit_mode=self.fit.currentData(), mask_mode=self.mask_type.currentData(),
            brightness=self.brightness.value(), contrast=self.contrast.value(),
            saturation=self.saturation.value(), trim_start=self.trim_start.value(),
            trim_end=self.trim_end.value(), masks=tuple(self.canvas.regions()),
            cta=self.cta.text(), source_url=self.source_url.text(),
            subtitle=self.subtitle.text(), voice=self.voice.text(),
            subtitle_asset=subtitle_asset, voice_asset=voice_asset,
        )

    def _restore_edit_state(self, saved: ClipEditState) -> None:
        size_blocker = QSignalBlocker(self.output_size_combo)
        fit_blocker = QSignalBlocker(self.fit)
        index = next((index for index in range(self.output_size_combo.count())
                      if tuple(self.output_size_combo.itemData(index)) == saved.output_size), -1)
        if index < 0:
            self.output_size_combo.addItem(f"{saved.output_size[0]}×{saved.output_size[1]}", saved.output_size)
            index = self.output_size_combo.count() - 1
        self.output_size_combo.setCurrentIndex(index)
        self.fit.setCurrentIndex(self.fit.findData(saved.fit_mode))
        self.mask_type.setCurrentIndex(self.mask_type.findData(saved.mask_mode))
        for name in ("brightness", "contrast", "saturation", "trim_start", "trim_end"):
            getattr(self, name).setValue(getattr(saved, name))
        for name in ("cta", "source_url", "subtitle", "voice"):
            getattr(self, name).setText(getattr(saved, name))
        self.canvas.set_regions(saved.masks)
        del size_blocker, fit_blocker

    def select_clip(self, item, _previous=None):
        if self.source is not None and self.source in self.sources:
            self._clip_states[self.source] = self._capture_edit_state()
        self._source_generation += 1
        self._frame_generation += 1
        self._frame_context = None
        self.canvas.clear_image()
        if item is None:
            self.source = None
            self._frame = None
            self._refresh_enabled()
            return
        source = Path(item.data(Qt.ItemDataRole.UserRole))
        self.source = source
        self._playback_offset = 0.0
        generation = self._source_generation
        self._frame = None
        self.source_duration = 0.0
        self._duration_ms = 0
        self.seek.setValue(0)
        self._restore_edit_state(self._clip_states.get(source, self._default_edit_state))
        self.preview_stack.setCurrentIndex(0)
        if self.player is not None:
            self.player.stop()
            self.player.setSource(QUrl.fromLocalFile(str(source)))
        self.clip_details.setText("Đang đọc thông số: " + source.name)
        self._refresh_enabled()

        def ready(info):
            if self.source != source or generation != self._source_generation:
                return
            self.source_duration = clip_duration(info)
            self._duration_ms = int(self.source_duration * 1000)
            streams = [x for x in info.get("streams", ()) if x.get("codec_type") == "video"]
            video = streams[0] if streams else {}
            self.clip_details.setText(
                f"{source.name}  •  {video.get('width', '?')}×{video.get('height', '?')}  •  "
                f"{self.source_duration:.1f}s"
            )
            self._position_changed(0)

        self.owner.job("Đọc video nguồn", lambda report: probe_video(source), ready)

    def remove_clip(self):
        index = self.clip_list.currentRow()
        if index < 0:
            return
        path = Path(self.clip_list.item(index).data(Qt.ItemDataRole.UserRole))
        if self.player:
            self.player.stop()
        self.sources.remove(path)
        self._clip_tokens.pop(path, None)
        self._asset_versions.pop((path, "voice"), None)
        self._asset_versions.pop((path, "subtitle"), None)
        self._clip_states.pop(path, None)
        self.clip_list.takeItem(index)
        if self.clip_list.count():
            self.clip_list.setCurrentRow(min(index, self.clip_list.count() - 1))
            selected = self.clip_list.currentItem()
            if selected is not None and self.source != Path(selected.data(Qt.ItemDataRole.UserRole)):
                self.select_clip(selected)
        else:
            self.select_clip(None)
            self.clip_details.setText("Chưa chọn video.")
        self._refresh_enabled()

    def clear_clips(self):
        if self.player:
            self.player.stop()
        self.sources.clear()
        self._clip_tokens.clear()
        self._asset_versions.clear()
        self._playback_offset = 0.0
        self._clip_states.clear()
        self.source = None
        self._source_generation += 1
        self._frame_generation += 1
        self._frame = None
        self._frame_context = None
        self.canvas.clear_image()
        self.clip_list.clear()
        self.canvas.clear_regions()
        self.clip_details.setText("Chưa chọn video.")
        self._refresh_enabled()

    def _refresh_enabled(self):
        available = self.source is not None and self.source.is_file()
        for button in (self.play_button, self.preview_button, self.export_one_button):
            button.setEnabled(available and not self._busy and (button is self.play_button or self._cta_valid))
        self.export_all_button.setEnabled(bool(self.sources) and not self._busy and self._cta_valid)
        self.add_button.setEnabled(not self._busy)
        self.remove_button.setEnabled(self.clip_list.currentRow() >= 0 and not self._busy)
        self.clear_button.setEnabled(bool(self.sources) and not self._busy)
        self.clip_count_label.setText(f"{len(self.sources)} clip")
        if len(self.sources) != self._library_count:
            self._library_count = len(self.sources)
            total = max(sum(self.library_splitter.sizes()), 350)
            desired = min(total // 2, 280, 84 + min(6, len(self.sources)) * 28)
            self.library_splitter.setSizes([max(120, desired), max(150, total - desired)])

    def _update_cta_preview(self):
        text = self.cta.text()
        width, height = self.output_size_combo.currentData()
        self.cta_preview.clear()
        severity = "normal"
        try:
            layout = layout_cta(text, width, height)
            self._cta_valid = True
            message = f"{len(text)}/140 ký tự"
            if text.strip():
                message += f" · {len(layout.lines)} dòng · {layout.font_size}px"
                if layout.reduced:
                    severity = "warning"
                    message += " · Đã tự giảm font để giữ đủ chữ."
                image = _overlay_image(EditPreset(width=width, height=height, cta=text))
                if layout.background:
                    image = image.crop(layout.background)
                rgba = image.tobytes("raw", "RGBA")
                qimage = QImage(rgba, image.width, image.height, QImage.Format.Format_RGBA8888).copy()
                self.cta_preview.setPixmap(QPixmap.fromImage(qimage).scaled(260, 130,
                    Qt.AspectRatioMode.KeepAspectRatio, Qt.TransformationMode.SmoothTransformation))
        except ValueError as exc:
            self._cta_valid = False
            severity = "error"
            message = f"{len(text)}/140 ký tự · {exc}"
        self.cta_feedback.setText(message)
        self.cta_feedback.setProperty("severity", severity)
        self.cta_feedback.style().unpolish(self.cta_feedback)
        self.cta_feedback.style().polish(self.cta_feedback)
        self._refresh_enabled()

    def _position_changed(self, position):
        if not self._dragging and self._duration_ms > 0:
            self.seek.setValue(min(1000, max(0, round(position * 1000 / self._duration_ms))))
        self.time_label.setText(
            f"{seconds_label(position)} / {seconds_label(self._duration_ms)}"
        )

    def _duration_changed(self, duration):
        if duration > 0:
            self._duration_ms = duration
            self._position_changed(self.current_millis())

    def _player_error(self, _error, message):
        if message and self.source:
            self.status_label.setText("Phát video gặp lỗi: " + message[:200] +
                                      ". Có thể dùng xem khung FFmpeg và xuất MP4.")

    def current_millis(self):
        return int(self.player.position()) if self.player else round(
            self.seek.value() * self._duration_ms / 1000
        )

    def current_seconds(self):
        return self._playback_offset + self.current_millis() / 1000

    def _start_scrub(self):
        self._dragging = True

    def _end_scrub(self):
        self._dragging = False
        position = round(self.seek.value() * self._duration_ms / 1000)
        if self.player:
            self.player.setPosition(position)
        self._position_changed(position)

    def play_pause(self):
        if not self.source:
            return
        self.preview_stack.setCurrentIndex(0)
        if self.player is None:
            self.show_mask_frame()
            return
        if self.player.playbackState() == QMediaPlayer.PlaybackState.PlayingState:
            self.player.pause()
            self.play_button.setText("▶ Phát")
        else:
            self.player.play()
            self.play_button.setText("⏸ Tạm dừng")

    def restore_original(self):
        if not self.source:
            return
        self._playback_offset = 0.0
        self._duration_ms = round(self.source_duration * 1000)
        if self.player:
            self.player.stop()
            self.player.setSource(QUrl.fromLocalFile(str(self.source)))
            self.player.setPosition(0)
        self.preview_stack.setCurrentIndex(0)
        self.play_button.setText("▶ Phát")
        self.status_label.setText("Đã quay lại video gốc, các chỉnh sửa vẫn được giữ.")

    def _choose_optional(self, widget, kind):
        file, _ = QFileDialog.getOpenFileName(self, "Chọn tệp", "", kind)
        if file:
            if widget is self.voice or widget is self.subtitle:
                self._invalidate_asset_request("voice" if widget is self.voice else "subtitle")
            widget.setText(file)

    def choose_output_folder(self):
        folder = QFileDialog.getExistingDirectory(
            self, "Chọn thư mục xuất video", self.output_folder.text()
        )
        if folder:
            self.output_folder.setText(folder)

    def reset_picture(self):
        self.brightness.setValue(0)
        self.contrast.setValue(1)
        self.saturation.setValue(1)
        self.trim_start.setValue(0)
        self.trim_end.setValue(0)

    def _preset(self) -> EditPreset:
        return preset_from_editor_state(self._capture_edit_state())

    def _authorized_preset(self) -> EditPreset:
        if not self.rights.isChecked():
            raise PermissionError("Hãy xác nhận bạn có quyền chỉnh sửa và sử dụng các video.")
        return self._preset()

    def _geometry_changed(self):
        self._frame_generation += 1
        self._frame = None
        self._frame_context = None
        had_regions = bool(self.canvas.regions())
        self.canvas.clear_regions()
        self.canvas.clear_image()
        self.preview_stack.setCurrentIndex(0)
        self.status_label.setText("Đã đổi khung/căn ảnh. " +
            ("Đã xóa vùng che cũ; " if had_regions else "") + "nhấn Vùng che để nạp khung mới.")

    def _matches_frame(self, context: FrameContext) -> bool:
        return (self._frame_context == context and self.source == context.clip
                and self._source_generation == context.source_generation
                and self._frame_generation == context.generation
                and tuple(self.output_size_combo.currentData()) == context.output_size
                and self.fit.currentData() == context.fit)

    def show_mask_frame(self):
        if not self.source:
            return self._error("Hãy chọn một file video trước.")
        if self.player:
            self.player.pause()
            self.play_button.setText("▶ Phát")
        path = self.source
        self._frame_generation += 1
        position = self.current_seconds()
        fit = self.fit.currentData()
        w, h = self.output_size_combo.currentData()
        context = FrameContext(path, position, (w, h), fit, self._frame_generation, self._source_generation)
        self._frame_context = context
        self._frame = None
        self.canvas.clear_image()
        if w > h:
            width, height = 640, 360
        elif w == h:
            width, height = 480, 480
        else:
            width, height = 360, 640
        digest = hashlib.sha256(str(path).encode("utf-8")).hexdigest()[:16]
        temp = user_data_dir() / "previews" / f"{digest}-{round(position * 10)}-{w}x{h}-{fit}-{context.generation}.png"
        def ready(frame):
            if not self._matches_frame(context):
                return
            self._frame = Path(frame)
            self.canvas.set_image(frame)
            self.preview_stack.setCurrentIndex(1)
            self.status_label.setText("Kéo chuột trên video để khoanh vùng che chữ.")
        self.owner.job(
            "Đọc khung video", lambda report: extract_preview_frame(
                path, temp, seconds=position, fit=fit, width=width, height=height
            ), ready, resource="render", priority=10, clip=path
        )

    def detect_subtitles(self):
        if not self.source:
            return self._error("Chọn video trước khi nhận diện phụ đề.")
        if not self._frame:
            return self._error("Nhấn “Khoanh vùng che” để nạp một khung hình trước.")
        frame = self._frame
        context = self._frame_context
        if context is None or not self._matches_frame(context):
            return self._error("Khung đã cũ. Nạp lại khung trước khi nhận diện.")
        def done(result):
            regions, message = result
            if self._frame != frame or not self._matches_frame(context):
                return
            old = self.canvas.regions()
            self.canvas.set_regions((old + regions)[:12])
            self.status_label.setText(message)
            QMessageBox.information(self, "OCR tiếng Trung", message)
        self.owner.job("Nhận diện chữ Trung", lambda report: suggest_chinese_regions(frame), done)

    def _check_subtitles(self, preset):
        if not preset.subtitle:
            return True
        issues = audit_srt(preset.subtitle)
        problems = [item for item in issues if item.severity == "error"]
        if problems:
            raise ValueError("SRT có timecode không hợp lệ. Sửa phụ đề trước khi xuất.")
        if issues:
            result = QMessageBox.question(
                self, "Cảnh báo phụ đề",
                f"Có {len(issues)} cảnh báo về tốc độ đọc hoặc độ dài. Tiếp tục?",
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            )
            return result == QMessageBox.StandardButton.Yes
        return True

    def _render_progress(self, message: str):
        self.status_label.setText(message)
        match = re.match(r"(\d+)%", message)
        if match:
            self.busy_bar.setRange(0, 100)
            self.busy_bar.setValue(int(match.group(1)))

    def _busy_state(self, active, message):
        self._busy = active
        self._refresh_enabled()
        self.busy_bar.setVisible(active)
        if active:
            self.busy_bar.setRange(0, 0)
        else:
            self.busy_bar.setRange(0, 100)
            self.busy_bar.setValue(0)
        self.status_label.setText(message)

    def render_preview(self):
        if not self.source:
            return self._error("Hãy nhập một video thật trước khi xem thử.")
        try:
            preset = self._authorized_preset()
            if not self._check_subtitles(preset):
                return
            sample = preview_preset(preset, source_duration=self.source_duration)
            source = self.source
            # Do not replace a preview while Qt's player may keep it open on Windows.
            destination = safe_output_path(
                user_data_dir() / "previews",
                Path("preview-" + hashlib.sha256(str(source).encode()).hexdigest()[:12] + ".mp4"),
            )
        except (ValueError, PermissionError, FileNotFoundError) as exc:
            return self._error(str(exc))
        self._busy_state(True, "Đang chờ lượt xem trước…")
        source_generation = self._source_generation
        def done(result):
            self._busy_state(False, "Đã tạo video xem trước: " + str(result))
            if self.source != source or source_generation != self._source_generation:
                return  # Do not switch playback to an unrelated clip.
            self.preview_stack.setCurrentIndex(0)
            if self.player:
                self.player.stop()
                self._playback_offset = sample.trim_start
                self.player.setSource(QUrl.fromLocalFile(str(result)))
                self.player.play()
                self.play_button.setText("⏸ Tạm dừng")
            else:
                QDesktopServices.openUrl(QUrl.fromLocalFile(str(result)))
        self.owner.job(
            "Render xem thử video thật",
            lambda progress: render_video(source, destination, sample, progress),
            done,
            lambda error: self._busy_state(False, "Render xem thử thất bại: " + error[:200]), resource="render", priority=10, clip=source,
            on_cancel=lambda: self._busy_state(False, "Đã hủy xem thử."), on_progress=self._render_progress,
        )

    def export(self, *, batch: bool):
        files = tuple(self.sources) if batch else ((self.source,) if self.source else ())
        if not files:
            return self._error("Hãy chọn file video trước khi xuất.")
        try:
            # The UI owns a single inspector. Freeze its current state and
            # combine it with *each clip's own* previously saved state.
            # Do not apply the selected clip's mask or trim to other sources.
            if not self.rights.isChecked():
                raise PermissionError("Hãy xác nhận quyền biên tập và sử dụng tất cả video.")
            if not self.output_folder.text().strip():
                raise ValueError("Chưa chọn thư mục xuất.")
            folder = Path(self.output_folder.text()).expanduser().resolve()
            current_state = self._capture_edit_state()
            states = dict(self._clip_states)
            if self.source is not None:
                states[self.source] = current_state
            allocated: set[Path] = set()
            jobs: list[tuple[Path, Path, EditPreset]] = []
            for source in files:
                state = states.get(source, self._default_edit_state)
                preset = preset_from_editor_state(state)
                if not self._check_subtitles(preset):
                    return
                jobs.append((source, safe_output_path(folder, source, allocated), preset))
            if batch and len(files) > 1:
                answer = QMessageBox.question(
                    self, "Xuất hàng loạt", f"Xuất {len(files)} clip với thiết lập riêng của từng clip?\n"
                    "File gốc sẽ không bị ghi đè.",
                    QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                )
                if answer != QMessageBox.StandardButton.Yes:
                    return
        except (ValueError, KeyError, TypeError, PermissionError, OSError, FileNotFoundError) as exc:
            return self._error(str(exc))
        self._busy_state(True, f"Đang chờ xuất {len(jobs)} clip…")

        def task(progress: Progress) -> ExportResult:
            outputs: list[Path] = []
            failures: list[ExportFailure] = []
            for i, (source, target, preset) in enumerate(jobs, 1):
                try:
                    check_cancelled()
                    progress(f"[{i}/{len(jobs)}] Render video: {source.name}")
                    outputs.append(render_video(source, target, preset, progress))
                    check_cancelled()
                except CancelledError:
                    raise TaskCancelled(ExportResult(tuple(outputs), tuple(failures))) from None
                except Exception as exc:
                    failures.append(ExportFailure(source, redact(str(exc))[:350]))
            if not outputs:
                raise RuntimeError("Không xuất được MP4 nào.\n" + "\n".join(item.error for item in failures[:4]))
            return ExportResult(tuple(outputs), tuple(failures))

        def done(result: ExportResult):
            outputs, failures = result.outputs, result.failures
            self._last_export = outputs[0]
            self.open_output_button.setEnabled(True)
            self._busy_state(
                False,
                f"Đã xuất {len(outputs)} file MP4 ở {folder}" +
                (f" · {len(failures)} clip lỗi" if failures else ""),
            )
            if failures:
                QMessageBox.warning(self, "Một số clip lỗi", "\n".join(f"{item.source.name}: {item.error}" for item in failures[:8]))
            else:
                QMessageBox.information(
                    self, "Đã xuất video thật",
                    f"Đã xuất {len(outputs)} MP4 và kiểm tra bằng FFprobe.\n"
                    f"File đầu tiên: {outputs[0]}",
                )

        def partial(result: ExportResult):
            if result.outputs:
                self._last_export = result.outputs[0]
                self.open_output_button.setEnabled(True)
            self._busy_state(False, f"Đã hủy xuất. Đã giữ {len(result.outputs)} MP4 hoàn tất; "
                                   f"{len(result.failures)} clip lỗi trước khi hủy.")
        self.owner.job(
            "Xuất MP4 bằng FFmpeg", task, done,
            lambda error: self._busy_state(False, "Render thất bại: " + error[:240]), resource="render",
            on_cancel=lambda: self._busy_state(False, "Đã hủy xuất video."), on_progress=self._render_progress,
            on_partial=partial,
        )

    def open_output(self):
        if self._last_export and self._last_export.is_file():
            QDesktopServices.openUrl(QUrl.fromLocalFile(str(self._last_export)))
        else:
            self._error("Chưa có video đã xuất để mở.")

    def _error(self, message):
        self.status_label.setText(message)
        QMessageBox.warning(self, "Studio video", message)

    def dragEnterEvent(self, event):
        if any(url.isLocalFile() for url in event.mimeData().urls()):
            event.acceptProposedAction()
        else:
            event.ignore()

    def dropEvent(self, event):
        urls = [u.toLocalFile() for u in event.mimeData().urls() if u.isLocalFile()]
        self.import_files(urls)
        event.acceptProposedAction()
