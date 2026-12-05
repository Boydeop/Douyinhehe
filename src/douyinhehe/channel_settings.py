"""Channel selection and forms driven by Postiz integration-setting schemas."""
from __future__ import annotations

import json
from typing import NamedTuple

from PySide6.QtCore import Qt
from PySide6.QtWidgets import (
    QCheckBox, QComboBox, QDialog, QDialogButtonBox, QDoubleSpinBox, QFormLayout,
    QHBoxLayout, QLabel, QLineEdit, QListWidget, QListWidgetItem, QPlainTextEdit,
    QScrollArea, QStackedWidget, QVBoxLayout, QWidget,
)

LABELS = {"title": "Tiêu đề", "type": "Chế độ", "privacy_level": "Quyền riêng tư",
          "post_type": "Loại bài", "duet": "Cho phép Duet", "stitch": "Cho phép Stitch",
          "comment": "Cho phép bình luận", "made_with_ai": "Nội dung AI",
          "video_made_with_ai": "Video AI", "selfDeclaredMadeForKids": "Dành cho trẻ em"}


Control = QComboBox | QCheckBox | QDoubleSpinBox | QPlainTextEdit | QLineEdit


class SettingControl(NamedTuple):
    control: Control
    enabled: QCheckBox
    definition: dict
    kind: str


class SettingsForm(QWidget):
    def __init__(self, schema: dict, error: str = ""):
        super().__init__()
        self.error = error
        self.controls: dict[str, SettingControl] = {}
        form = QFormLayout(self)
        form.setRowWrapPolicy(QFormLayout.RowWrapPolicy.WrapLongRows)
        form.setFieldGrowthPolicy(QFormLayout.FieldGrowthPolicy.AllNonFixedFieldsGrow)
        if error:
            label = QLabel(error)
            label.setWordWrap(True)
            form.addRow(label)
        if not error and not schema.get("properties"):
            form.addRow(QLabel("Kênh này không yêu cầu cấu hình bổ sung."))
        required = set(schema.get("required", []))
        control: Control
        for name, definition in schema.get("properties", {}).items():
            if name == "__type":
                continue
            kind = definition.get("type", "string")
            if isinstance(kind, list):
                kind = next((item for item in kind if item != "null"), "string")
            if definition.get("enum"):
                control = QComboBox()
                control.addItem("Chọn giá trị", None)
                for value in definition["enum"]:
                    control.addItem(str(value), value)
            elif kind == "boolean":
                control = QCheckBox("Có")
            elif kind in {"integer", "number"}:
                control = QDoubleSpinBox()
                control.setDecimals(0 if kind == "integer" else 3)
                control.setRange(definition.get("minimum", -1e9), definition.get("maximum", 1e9))
            elif kind in {"array", "object"} or "$ref" in definition:
                control = QPlainTextEdit()
                control.setMaximumHeight(85)
                control.setPlaceholderText("Cấu hình nâng cao · JSON " + kind)
            else:
                control = QLineEdit()
                if "maxLength" in definition:
                    control.setMaxLength(definition["maxLength"])
            control.setToolTip(str(definition.get("description", "")))
            enabled = QCheckBox(LABELS.get(name, definition.get("title", name)))
            enabled.setChecked(name in required)
            enabled.setEnabled(name not in required)
            control.setEnabled(enabled.isChecked())
            enabled.toggled.connect(control.setEnabled)
            form.addRow(enabled, control)
            self.controls[name] = SettingControl(control, enabled, definition, kind)

    def values(self) -> dict:
        if self.error:
            raise ValueError(self.error + " Có thể nhập cấu hình đã xác minh trong phần nâng cao.")
        result: dict[str, object] = {}
        value: object
        for name, field in self.controls.items():
            control, enabled, definition, kind = field
            if not enabled.isChecked():
                continue
            if isinstance(control, QComboBox):
                value = control.currentData()
                if value is None:
                    raise ValueError(f"Hãy chọn giá trị cho {LABELS.get(name, name)}.")
            elif isinstance(control, QCheckBox):
                value = control.isChecked()
            elif isinstance(control, QDoubleSpinBox):
                value = control.value()
                if kind == "integer":
                    value = int(value)
            elif isinstance(control, QPlainTextEdit):
                value = json.loads(control.toPlainText())
            else:
                value = control.text().strip()
                if len(value) < max(1, definition.get("minLength", 0)):
                    raise ValueError(f"Cần điền {LABELS.get(name, name)}.")
            result[name] = value
        return result


class ChannelSettings(QWidget):
    def __init__(self):
        super().__init__()
        self.channels: list[dict] = []
        self.forms: list[SettingsForm] = []
        self.list = QListWidget()
        self.list.setMaximumWidth(250)
        self.stack = QStackedWidget()
        empty = QLabel("Tải các kênh Postiz để chọn nơi đăng và điền cấu hình.")
        empty.setWordWrap(True)
        self.stack.addWidget(empty)
        self.list.currentRowChanged.connect(self.stack.setCurrentIndex)
        layout = QHBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.addWidget(self.list)
        layout.addWidget(self.stack, 1)
        self.setMinimumHeight(230)

    def set_channels(self, channels: list[dict]) -> None:
        self.channels = channels
        self.list.clear()
        self.forms.clear()
        while self.stack.count():
            widget = self.stack.widget(0)
            if widget is not None:
                self.stack.removeWidget(widget)
                widget.deleteLater()
        for channel in channels:
            provider = channel.get("identifier") or channel.get("provider") or channel.get("type", "")
            item = QListWidgetItem(f"{channel.get('name') or channel['id']} · {provider}")
            item.setFlags(item.flags() | Qt.ItemFlag.ItemIsUserCheckable)
            item.setCheckState(Qt.CheckState.Unchecked)
            self.list.addItem(item)
            form = SettingsForm(channel.get("schema", {}), channel.get("schema_error", ""))
            self.forms.append(form)
            scroll = QScrollArea()
            scroll.setWidgetResizable(True)
            scroll.viewport().setObjectName("pageViewport")
            form.setObjectName("pageContent")
            scroll.setWidget(form)
            self.stack.addWidget(scroll)
        if channels:
            self.list.setCurrentRow(0)

    def selected(self) -> list[dict]:
        result = []
        for index, channel in enumerate(self.channels):
            if self.list.item(index).checkState() != Qt.CheckState.Checked:
                continue
            provider = channel.get("identifier") or channel.get("provider") or channel.get("type", "")
            result.append({"id": channel["id"], "provider": provider,
                           "settings": {"__type": provider, **self.forms[index].values()}})
        if not result:
            raise ValueError("Hãy chọn ít nhất một kênh.")
        return result


class PublishReviewDialog(QDialog):
    def __init__(self, video, scheduled, caption: str, configurations: list[dict], parent=None):
        super().__init__(parent)
        self.setWindowTitle("Xem lại trước khi gửi")
        self.resize(620, 520)
        layout = QVBoxLayout(self)
        label = QLabel(f"Video {video.name}\nLịch {scheduled.isoformat()}")
        label.setWordWrap(True)
        layout.addWidget(label)
        content = QPlainTextEdit()
        content.setReadOnly(True)
        lines = [caption, ""]
        for configuration in configurations:
            lines.append(f"{configuration['provider']} · {configuration['id']}")
            lines.extend(f"  {LABELS.get(key, key)} = {value}"
                         for key, value in configuration["settings"].items() if key != "__type")
        content.setPlainText("\n".join(lines))
        layout.addWidget(content)
        buttons = QDialogButtonBox(QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel)
        buttons.accepted.connect(self.accept)
        buttons.rejected.connect(self.reject)
        layout.addWidget(buttons)
