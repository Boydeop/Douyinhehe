"""Desktop download workflow coordination."""
from __future__ import annotations

from ..view_contracts import DesktopView

from pathlib import Path

from PySide6.QtCore import QUrl
from PySide6.QtGui import QDesktopServices
from PySide6.QtWidgets import (
    QApplication, QMessageBox,
)

from ..tasks import check_cancelled
from ..core import LicenseGrant
from ..downloader import (download_authorized, parse_douyin_urls, is_channel_url,
                         f2_worker_executable, selected_video_from_profile,
                         offline_downloader_health)
from ..logging_support import redact


class DownloadController:
    def __init__(self, view: DesktopView):
        self.view = view

    def refresh_download_history(self):
        view = self.view
        view.down_history.set_query(
            lambda offset: view.store.sources(downloaded_only=True, limit=13, offset=offset))

    def on_down_urls_change(self, *_):
        view = self.view
        text = view.download_urls.toPlainText().strip()
        if not text:
            view.down_selected_btn.setEnabled(False)
            view.down_detect.setText("Nhập URL Douyin để xác định chế độ tải.")
            view.down_engine.setText("Video/link ngắn: F2 ưu tiên, yt-dlp dự phòng    •    Kênh: F2")
            return
        try:
            urls = parse_douyin_urls(text)
            profiles = sum(is_channel_url(link) for link in urls)
            videos = len(urls) - profiles
            view.down_selected_btn.setEnabled(
                len(urls) == 1 and selected_video_from_profile(urls[0]) is not None)
            mode = view.down_mode.currentData()
            if mode == "auto":
                view.down_detect.setText(
                    f"Nhận diện: {profiles} kênh, {videos} liên kết video. "
                    "Ứng dụng sẽ chọn đúng engine cho từng URL."
                )
            else:
                view.down_detect.setText(f"Nhận diện: {profiles} kênh, {videos} liên kết video.")
            ready = f2_worker_executable() is not None
            view.down_engine.setText(
                ("F2: đã cài trong bản portable" if ready else
                 "F2: chưa tìm thấy engine trong thư mục bin") +
                "   •   Video/link ngắn: F2 trước, yt-dlp dự phòng"
            )
        except ValueError as exc:
            view.down_selected_btn.setEnabled(False)
            view.down_detect.setText(str(exc))
            view.down_engine.setText("Hãy nhập liên kết Douyin HTTPS hợp lệ.")

    def on_check_download_engines(self):
        view = self.view
        def report(result):
            lines = []
            for name, health in result.items():
                label = "Sẵn sàng" if health["ready"] else "Cần sửa"
                lines.append(f"{name}: {label}\n{health['detail']}")
            QMessageBox.information(
                view.dialog_parent, "Kiểm tra bộ tải ngoại tuyến",
                "\n\n".join(lines) + "\n\nLưu ý: kết quả này không xác nhận link Douyin tải được.",
            )
        view.job("Kiểm tra F2 và yt-dlp", lambda progress: offline_downloader_health(), report)

    def _paste_download_links(self):
        view = self.view
        text = QApplication.clipboard().text().strip()
        if not text:
            view.log("Clipboard trống")
            return
        # Clipboard data is user input; parser validates HTTPS and the Douyin host
        # when the user starts a download. Never execute or open the pasted URL.
        if view.download_urls.toPlainText().strip():
            view.download_urls.insertPlainText("\n")
        view.download_urls.insertPlainText(text)

    def open_download_folder(self):
        view = self.view
        raw = view.down_folder.text().strip()
        if not raw:
            return view.alert("Chưa chọn thư mục tải video.")
        folder = Path(raw).expanduser().resolve()
        try:
            folder.mkdir(parents=True, exist_ok=True)
            if not QDesktopServices.openUrl(QUrl.fromLocalFile(str(folder))):
                raise OSError("Windows không mở được thư mục này.")
        except (OSError, ValueError) as exc:
            view.alert(exc)

    def on_download_selected_video(self):
        view = self.view
        try:
            urls = parse_douyin_urls(view.download_urls.toPlainText())
            if len(urls) != 1:
                raise ValueError("Hãy nhập một URL hồ sơ có video được chọn.")
            selected = selected_video_from_profile(urls[0])
            if selected is None:
                raise ValueError("Link không chứa ?vid= hợp lệ.")
            view.download_urls.setPlainText(selected)
            view.down_mode.setCurrentIndex(0)
            view.log("Đã chọn video đang mở: " + selected)
        except ValueError as exc:
            view.alert(exc)

    def on_download(self):
        view = self.view
        try:
            urls = parse_douyin_urls(view.download_urls.toPlainText())
            grants = [LicenseGrant(url, "", "", view.check_commercial.isChecked(),
                                   view.check_derivative.isChecked()) for url in urls]
            for grant in grants:
                grant.validate()
            folder = Path(view.down_folder.text()).expanduser()
            limit = view.down_limit.value()
            mode = view.down_mode.currentData()
            niche = view.down_niche.currentText()
            if mode == "channel" and any(not is_channel_url(url) for url in urls):
                raise ValueError("Chế độ Nguyên kênh chỉ nhận URL /user/....")
            if mode == "batch" and any(is_channel_url(url) for url in urls):
                raise ValueError("Bạn đã dán URL kênh. Chuyển sang Tự nhận diện để dùng F2.")
            if limit == 0 and any(is_channel_url(url) for url in urls):
                answer = QMessageBox.question(
                    view.dialog_parent, "Tải không giới hạn",
                    "Tải toàn bộ nội dung kênh có thể tốn nhiều dung lượng. Tiếp tục?",
                    QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No)
                if answer != QMessageBox.StandardButton.Yes:
                    return
            if mode == "batch" and limit == 0:
                raise ValueError("Video đơn lẻ yêu cầu giới hạn tải lớn hơn 0.")
        except Exception as exc:
            return view.alert(exc)

        view.down_button.setEnabled(False)
        view.down_progress.setRange(0, 0)
        view.down_progress.setFormat("Đang tải...")
        def task(report):
            completed = 0
            downloaded_files = []
            failed = []
            for index, grant in enumerate(grants, 1):
                check_cancelled()
                report(f"Nguồn {index}/{len(grants)}: {grant.original_url}")
                try:
                    view.store.register_download_source(grant, niche)
                    files = download_authorized(
                        grant.original_url, folder, grant, view.store, limit, report, mode=mode)
                    downloaded_files.extend(files)
                    completed += len(files)
                except Exception as exc:
                    check_cancelled()
                    failed.append(f"{index}: {redact(str(exc))}")
                    report(f"Không thành công nguồn {index}: {redact(str(exc))}")
            if failed and completed == 0:
                raise RuntimeError("Không tải được video. Chi tiết từ engine:\n" +
                                   "\n".join(failed[:4]))
            return completed, failed, downloaded_files

        def done(result):
            completed, failed, downloaded_files = result
            view.down_button.setEnabled(True)
            view.down_progress.setRange(0, 100)
            view.down_progress.setValue(100 if not failed else 0)
            view.down_progress.setFormat(f"{completed} video mới" if not failed else
                                         f"{completed} video, {len(failed)} nguồn lỗi")
            view.refresh_sources()
            view.refresh_download_history()
            if downloaded_files:
                view.editor_workspace.import_files(downloaded_files)
                view.down_open_studio.setEnabled(True)
            if failed:
                QMessageBox.warning(view.dialog_parent, "Một số nguồn chưa tải được",
                                    "\n".join(failed[:8]) + "\nBạn có thể thử từng URL video.")
            else:
                QMessageBox.information(view.dialog_parent, "Đã hoàn tất", f"Đã ghi nhận {completed} video mới.")

        def failed(_):
            view.down_button.setEnabled(True)
            view.down_progress.setRange(0, 100)
            view.down_progress.setValue(0)
            view.down_progress.setFormat("Lỗi tải")
        view.job("Tải Douyin", task, done, on_error=failed, resource="download",
                 on_cancel=lambda: failed("Đã hủy"))
