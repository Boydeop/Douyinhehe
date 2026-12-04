"""Desktop batch workflow coordination."""
from __future__ import annotations

from pathlib import Path
from threading import Event

from PySide6.QtWidgets import (
    QMessageBox,
)

from ..batch import create_local_manifest, enqueue_manifest, run_queue
from ..core import user_data_dir


class BatchController:
    def __init__(self, view):
        self.view = view
        self._cancel: Event | None = None

    def _finish_manifest(self):
        view = self.view
        self._cancel = None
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

        view.job(title, lambda report: task(report, cancel.is_set), complete,
                 lambda error: self._finish_manifest(), on_progress=self._manifest_progress,
                 on_cancel=self._finish_manifest)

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

    def refresh_batch(self):
        view = self.view
        lines = [f"#{j['id']} · {j['status']} · thử {j['attempts']} · "
                 f"{(j['result_path'] or j['error'] or j['job_key'][:10])[:110]}"
                 for j in view.store.render_jobs()]
        view.batch_view.setPlainText("\n".join(lines) or "Hàng đợi trống")
        view.log("Hàng đợi: " + str(view.store.render_counts()))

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
        target = Path(view.batch_out.text())
        view.job("Batch Render 2.0", lambda progress: run_queue(view.store, target, progress),
                 lambda report: (view.log("Batch: " + str(report)), view.refresh_batch()), resource="render")

    def on_batch_retry(self):
        view = self.view
        view.log(f"Đã mở lại {view.store.retry_failed_renders()} tác vụ lỗi.")
        view.refresh_batch()

    def on_batch_recover(self):
        view = self.view
        yes = QMessageBox.question(
            view, "Khôi phục tác vụ", "Khôi phục các render đã hết thời hạn sở hữu?\n"
            "Worker ngừng gửi tín hiệu trong 2 phút sẽ hết thời hạn.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No)
        if yes == QMessageBox.StandardButton.Yes:
            view.log(f"Đã khôi phục {view.store.recover_interrupted_renders()} tác vụ.")
            view.refresh_batch()


