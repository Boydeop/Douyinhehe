"""Desktop settings workflow coordination."""
from __future__ import annotations

from ..view_contracts import DesktopView

from pathlib import Path

from PySide6.QtWidgets import (
    QFileDialog,
    QMessageBox,
)

from ..core import user_data_dir
from ..credentials import save_secret
from ..diagnostics import downloader_status, update_ytdlp
from ..logging_support import export_redacted_logs


class SettingsController:
    def __init__(self, view: DesktopView):
        self.view = view

    def on_scrub_private(self):
        view = self.view
        confirm = QMessageBox.question(view.dialog_parent, "Xóa dữ liệu riêng tư cũ",
             "Xóa vĩnh viễn thông tin tác giả, hợp đồng và ngày hết hạn lưu trong SQLite?\n"
             "Không xóa các video hay file JSON đã xuất ra từ các phiên bản cũ.",
             QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No)
        if confirm == QMessageBox.StandardButton.Yes:
            view.store.scrub_private_metadata()
            view.log("Đã xóa metadata riêng tư cũ khỏi SQLite.")
            view.refresh_sources()

    def on_downloader_check(self):
        view = self.view
        status = downloader_status()
        message = f"Phiên bản: {status.version or 'chưa có'}\nNguồn: {status.origin}\n{status.diagnostic}"
        QMessageBox.information(view.dialog_parent, "Kiểm tra yt-dlp", message)

    def on_downloader_update(self):
        view = self.view
        answer = QMessageBox.question(view.dialog_parent, "Cập nhật yt-dlp", "Tải yt-dlp.exe từ GitHub chính thức, "
                                      "xác minh 2 nguồn SHA-256 và lưu vào thư mục người dùng?\n"
                                      "Không thay đổi file .exe của Douyinhehe.",
                                      QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No)
        if answer == QMessageBox.StandardButton.Yes:
            view.job("Cập nhật yt-dlp", lambda report: update_ytdlp(confirmed=True),
                     lambda status: view.log(status.diagnostic + " · " + status.version))

    def on_ocr_check(self):
        view = self.view
        """Inspect locally bundled OCR assets without network or model downloads."""
        from .ocr_support import check_ocr_assets

        def done(status):
            message = status.message + (
                "\n\nĐây là kiểm tra file model. Bản Windows còn chạy "
                "OCR suy luận thật trong --ocr-view-test."
            )
            if status.ready:
                QMessageBox.information(view.dialog_parent, "RapidOCR ngoại tuyến", message)
            else:
                QMessageBox.warning(view.dialog_parent, "RapidOCR chưa sẵn sàng", message)

        view.job("Kiểm tra RapidOCR", lambda progress: check_ocr_assets(), done)

    def on_export_logs(self):
        view = self.view
        target, _ = QFileDialog.getSaveFileName(view.dialog_parent, "Lưu nhật ký an toàn",
                            str(user_data_dir() / "Douyinhehe-diagnostics.jsonl"), "JSON Lines (*.jsonl)")
        if not target:
            return
        try:
            file = export_redacted_logs(Path(target))
            view.log(f"Đã xuất log đã che khóa: {file}")
        except Exception as exc:
            view.alert(exc)

    def on_secret(self, key, field):
        view = self.view
        try:
            save_secret(key, field.text())
            field.clear()
            view.log("Đã lưu bí mật trong kho thông tin đăng nhập hệ điều hành: " + key)
        except Exception as exc:
            view.alert(exc)
