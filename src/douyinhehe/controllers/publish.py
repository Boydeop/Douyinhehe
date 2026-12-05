"""Publishing coordination with durable duplicate detection and explicit reconciliation."""
from __future__ import annotations

from ..view_contracts import DesktopView

import json
import time
from concurrent.futures import CancelledError
from pathlib import Path

from PySide6.QtWidgets import QDialog, QMessageBox
from PySide6.QtCore import QTimer

from ..channel_settings import PublishReviewDialog
from ..assets import file_identity
from ..credentials import get_secret
from ..publisher import PostizClient, load_channel_schemas
from ..submissions import PublishRequest, reconciliation_candidates, submit_request
from ..async_tables import SQLPageLoader
from ..tasks import check_cancelled


class PublishController:
    def __init__(self, view: DesktopView):
        self.view = view
        self._pending = False
        self._channels_pending = False
        self._receipts: SQLPageLoader | None = None
        self.search_timer = QTimer(view.dialog_parent)
        self.search_timer.setSingleShot(True)
        self.search_timer.setInterval(200)
        self.search_timer.timeout.connect(lambda: self.refresh_receipts(reset=True))

    def _postiz_credentials(self):
        secret = get_secret("postiz")
        if not secret:
            raise ValueError("Chưa lưu Postiz API key ở Cài đặt.")
        return secret, self.view.postiz_base.text().strip()

    def _finish(self):
        self._pending = False
        self.view.schedule_button.setEnabled(True)
        self.refresh_receipts()

    def refresh_receipts(self, *, reset: bool = False):
        status = self.view.receipt_status.currentData()
        identifier = self.view.receipt_search.text().strip()
        def fetch(offset):
            rows = self.view.store.submissions(51, offset=offset, status=status, submission_id=identifier)
            for row in rows:
                check_cancelled()
                receipt = json.loads(row["receipt_json"])
                row["provider_ids"] = ", ".join(receipt.get("provider_ids", []))
                row["scheduled_at"] = receipt.get("scheduled_at") or json.loads(row["request_json"]).get("scheduled_at", "")
            return rows
        if self._receipts is None:
            self._receipts = SQLPageLoader(self.view, self.view.publication_receipts, "Đọc lịch sử lên lịch")
        self._receipts.refresh(fetch, reset=reset)

    def on_channels(self, *, refresh_schema: bool = False):
        view = self.view
        if self._channels_pending:
            return
        try:
            secret, base = self._postiz_credentials()
        except Exception as exc:
            return view.alert(exc)
        self._channels_pending = True

        def task(report):
            with PostizClient(secret, base) as client:
                return load_channel_schemas(client, refresh=refresh_schema)

        def done(channels):
            self._channels_pending = False
            view.channel_settings.set_channels(channels)
            view.log(f"Đã tải {len(channels)} kênh. Chọn kênh và điền cấu hình trước khi gửi.")

        def finish():
            self._channels_pending = False

        try:
            view.job("Tải các kênh Postiz", task, done, lambda error: finish(), on_cancel=finish)
        except Exception:
            finish()
            raise

    def on_schedule(self):
        view = self.view
        if self._pending:
            return
        self._pending = True
        view.schedule_button.setEnabled(False)
        try:
            if not view.postiz_review.isChecked():
                raise PermissionError("Cần đánh dấu duyệt quyền và kiểm tra trước khi đăng.")
            secret, base = self._postiz_credentials()
            video = Path(view.postiz_file.text())
            caption = view.postiz_caption.toPlainText().strip()
            configs = (json.loads(view.postiz_integrations.toPlainText()) if view.postiz_advanced.isChecked()
                       else view.channel_settings.selected())
            if not isinstance(configs, list):
                raise ValueError("Danh sách kênh phải là JSON array.")
            scheduled = view.postiz_date.dateTime().toPython().astimezone()
            if not video.is_file():
                raise FileNotFoundError(video)
            if "nguồn" not in caption.lower() and "source" not in caption.lower():
                raise ValueError("Mô tả phải ghi nguồn rõ ràng trước khi xuất bản.")
            identity = file_identity(video)
            review = PublishReviewDialog(video, scheduled, caption, configs, view.dialog_parent)
            if review.exec() != QDialog.DialogCode.Accepted:
                self._finish()
                return
        except Exception as exc:
            self._finish()
            return view.alert(exc)

        def task(report):
            request = PublishRequest.capture(video, scheduled, configs, caption, base, expected_identity=identity)
            with PostizClient(secret, base) as client:
                return submit_request(view.store, client, request)

        def done(receipt):
            self._finish()
            view.log(f"Submission {receipt['submission_id']} đã được Postiz nhận · "
                     f"{len(receipt['provider_ids'])} post ID. Xem trạng thái trong Postiz.")

        view.job("Đặt lịch đăng qua Postiz", task, done, lambda error: self._finish(), on_cancel=self._finish)

    def on_reconcile(self):
        view = self.view
        row = view.publication_receipts.selected_record()
        if not row or row["status"] not in {"unknown", "sending"}:
            return view.alert("Chọn lượt gửi đang chờ đối soát.")
        if row["status"] == "sending" and row["lease_expires"] > time.time():
            return view.alert("Lượt gửi đang hoạt động. Chờ kết quả trước khi đối soát.")
        try:
            secret, base = self._postiz_credentials()
            recorded_base = json.loads(row["request_json"])["base_url"]
            if base.rstrip("/") != recorded_base:
                raise ValueError("API URL hiện tại khác server của receipt.")
        except Exception as exc:
            return view.alert(exc)

        def task(report):
            with PostizClient(secret, base) as client:
                return reconciliation_candidates(client, row)

        def done(candidates):
            request = json.loads(row["request_json"])
            expected = {entry["id"] for entry in request["integrations"]}
            actual = {entry["integration_id"] for entry in candidates}
            if expected != actual or len(candidates) != len(expected):
                QMessageBox.information(view.dialog_parent, "Đối soát", "Chưa xác định đủ bài duy nhất cho các kênh. "
                                        "Kiểm tra trong Postiz trước khi cho phép gửi lại.")
                return
            details = "\n".join(f"{entry['id']} · {entry['integration_id']} · {entry['state']}" for entry in candidates)
            answer = QMessageBox.question(view.dialog_parent, "Xác nhận kết quả đối soát",
                "Các bài có cùng lịch, nội dung và kênh đích. Xác nhận thuộc lượt gửi này?\n" + details)
            if answer == QMessageBox.StandardButton.Yes:
                receipt = json.loads(row["receipt_json"])
                receipt.update(status="accepted", provider_ids=[entry["id"] for entry in candidates],
                               provider_posts=[{"post_id": entry["id"], "integration_id": entry["integration_id"]}
                                               for entry in candidates],
                               reconciliation="user_confirmed")
                view.store.update_submission(row["id"], "accepted", receipt)
                self.refresh_receipts()

        view.job("Đối soát Postiz", task, done)

    def confirm_not_sent(self):
        view = self.view
        if self._pending:
            return view.alert("Lượt gửi đang hoạt động. Chờ kết quả trước khi đối soát.")
        row = view.publication_receipts.selected_record()
        if not row or (row["status"] != "unknown" and not (row["status"] == "sending" and row["lease_expires"] <= time.time())):
            return view.alert("Chọn lượt gửi chưa xác định kết quả.")
        answer = QMessageBox.question(view.dialog_parent, "Xác nhận đã kiểm tra trong Postiz",
            "Bạn đã kiểm tra tất cả kênh và xác nhận lượt gửi này chưa tạo bài? "
            "Xác nhận sẽ cho phép gửi lại nội dung này.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No, QMessageBox.StandardButton.No)
        if answer == QMessageBox.StandardButton.Yes:
            receipt = json.loads(row["receipt_json"])
            receipt.update(status="not_sent", reconciliation="user_confirmed_no_posts")
            try:
                view.store.update_submission(row["id"], "not_sent", receipt)
            except Exception as exc:
                return view.alert(exc)
            self.refresh_receipts()
