"""Desktop batch workflow coordination."""
from __future__ import annotations

from ..view_contracts import DesktopView

from pathlib import Path
import json
from threading import Event

from PySide6.QtWidgets import (
    QMessageBox,
)

from ..batch import create_local_manifest, enqueue_manifest, run_queue
from ..core import user_data_dir
from ..tasks import TaskRecord
from ..async_tables import SQLPageLoader
from ..requests import LatestRequest


class BatchController:
    def __init__(self, view: DesktopView):
        self.view = view
        self._cancel: Event | None = None
        self._batch_active = False
        self._manifest_task_id: str | None = None
        self._pages: SQLPageLoader | None = None
        self._counts = LatestRequest()

    def _finish_manifest(self):
        view = self.view
        self._cancel = None
        self._manifest_task_id = None
        view.local_manifest_button.setEnabled(True)
        view.enqueue_manifest_button.setEnabled(True)
        view.manifest_cancel.setEnabled(False)
        view.manifest_progress.setVisible(False)

    def _manifest_progress(self, message: str):
        view = self.view
        view.manifest_progress.setFormat(message)
        prefix = message.partition("%")[0]
        if prefix.isdigit():
            view.manifest_progress.setValue(int(prefix))

    def cancel_manifest(self):
        if self._cancel is not None:
            self._cancel.set()
            if self._manifest_task_id:
                self.view.jobs.cancel(self._manifest_task_id)

    def _start_manifest(self, title, task, done):
        if self._cancel is not None:
            return
        view = self.view
        cancel = Event()
        self._cancel = cancel
        view.local_manifest_button.setEnabled(False)
        view.enqueue_manifest_button.setEnabled(False)
        view.manifest_cancel.setEnabled(True)
        view.manifest_progress.setValue(0)
        view.manifest_progress.setVisible(True)

        def complete(result):
            self._finish_manifest()
            done(result)

        record = view.job(title, lambda report: task(report, cancel.is_set), complete,
                 lambda error: self._finish_manifest(), on_progress=self._manifest_progress,
                 on_cancel=self._finish_manifest)
        self._manifest_task_id = record.id if record else None

    def on_local_manifest(self):
        view = self.view
        folder = Path(view.local_folder.text())
        target = user_data_dir() / "imports" / "local-videos.json"
        rights = view.local_rights.isChecked()

        def done(file):
            view.batch_manifest.setText(str(file))
            view.log("Đã tạo manifest: " + str(file))

        self._start_manifest(
            "Tạo manifest local",
            lambda report, cancelled: create_local_manifest(
                folder, target, rights_confirmed=rights, progress=report, cancelled=cancelled),
            done,
        )

    def refresh_batch(self, *, reset: bool = False, counts: bool = True):
        view = self.view
        status = view.batch_status.currentData()
        def fetch(offset):
            rows = view.store.render_jobs(51, offset=offset, status=status)
            for row in rows:
                row["source_file"] = Path(json.loads(row["payload"]).get("file", "")).name
            return rows
        if self._pages is None:
            self._pages = SQLPageLoader(view, view.batch_view, "Đọc hàng đợi render")
        self._pages.refresh(fetch, reset=reset)
        if counts:
            token = self._counts.begin(view.jobs.cancel)
            def done(values):
                if self._counts.current(token):
                    view.batch_summary.setText("Hàng đợi · " + " · ".join(
                        f"{label}: {values.get(key, 0)}" for key, label in
                        (("pending", "chờ"), ("running", "đang chạy"), ("done", "xong"), ("failed", "lỗi"))))
            record = view.job("Đếm hàng đợi", lambda report: view.store.render_counts(), done)
            self._counts.attach(token, record)

    def on_enqueue_manifest(self):
        view = self.view
        source = Path(view.batch_manifest.text())

        def done(result):
            added, existing = result
            view.log(f"Đã xếp hàng {added} file; {existing} tác vụ trùng được bỏ qua.")
            view.refresh_batch()

        self._start_manifest(
            "Nhập manifest",
            lambda report, cancelled: enqueue_manifest(
                view.store, source, progress=report, cancelled=cancelled),
            done,
        )

    def on_batch_run(self):
        view = self.view
        if self._batch_active:
            return
        self._batch_active = True
        view.batch_run.setEnabled(False)
        target = Path(view.batch_out.text())
        totals = {"done": 0, "failed": 0}
        active_record: TaskRecord | None = None

        def finish():
            self._batch_active = False
            view.batch_run.setEnabled(True)
            view.refresh_batch()

        def done(report):
            totals["done"] += report["done"]
            totals["failed"] += report["failed"]
            view.batch_summary.setText(f"Batch hiện tại · xong: {totals['done']} · lỗi: {totals['failed']}")
            cancelled = active_record is not None and active_record.cancel_requested.is_set()
            if report["pending"] and sum(totals.values()) < 500 and not cancelled:
                self.refresh_batch(counts=False)
                submit_next()
            else:
                finish()
                view.log("Batch: " + str(totals))

        def submit_next():
            nonlocal active_record
            active_record = view.job("Batch · clip tiếp theo", lambda report: run_queue(view.store, target, report, max_jobs=1),
                     done, lambda error: finish(), resource="batch", priority=-10, on_cancel=finish)

        submit_next()

    def on_batch_retry(self):
        view = self.view
        view.log(f"Đã mở lại {view.store.retry_failed_renders()} tác vụ lỗi.")
        view.refresh_batch()

    def retry_selected(self):
        row = self.view.batch_view.selected_record()
        if row and self.view.store.retry_render(row["id"]):
            self.view.log(f"Đã mở lại tác vụ {row['id']}.")
            self.view.refresh_batch()
        else:
            self.view.log("Chọn một tác vụ lỗi để thử lại.")

    def on_batch_recover(self):
        view = self.view
        yes = QMessageBox.question(
            view.dialog_parent, "Khôi phục tác vụ", "Khôi phục các render đã hết thời hạn sở hữu?\n"
            "Worker ngừng gửi tín hiệu trong 2 phút sẽ hết thời hạn.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No)
        if yes == QMessageBox.StandardButton.Yes:
            view.log(f"Đã khôi phục {view.store.recover_interrupted_renders()} tác vụ.")
            view.refresh_batch()
