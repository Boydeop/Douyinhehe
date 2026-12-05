"""Qt regressions for asynchronous editor handoffs and preview source time."""
import os
from pathlib import Path
from types import SimpleNamespace

import pytest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
pytest.importorskip("PySide6")

from PySide6.QtWidgets import QApplication
from douyinhehe.app import MainWindow


@pytest.fixture
def editor_window(tmp_path, monkeypatch):
    monkeypatch.setenv("DOUYINHEHE_HOME", str(tmp_path / "data"))
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "config"))
    monkeypatch.setenv("XDG_CACHE_HOME", str(tmp_path / "cache"))
    app = QApplication.instance() or QApplication([])
    window = MainWindow()
    jobs = []
    monkeypatch.setattr(window, "job", lambda name, task, done=None, fail=None, **kwargs: jobs.append((task, done)))
    editor = window.editor_workspace
    paths = [tmp_path / "a.mp4", tmp_path / "b.mp4"]
    for path in paths:
        path.write_bytes(b"placeholder")
    editor.import_files(paths)
    jobs.clear()
    yield window, editor, jobs, paths
    window.editor_workspace.mark_saved()
    window.close()
    app.processEvents()


@pytest.mark.parametrize("action,kind", [("on_translate", "subtitle"), ("on_voice", "voice")])
def test_results_follow_original_clip_after_switch(editor_window, monkeypatch, tmp_path, action, kind):
    import douyinhehe.controllers.subtitles as main

    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(main, "get_secret", lambda _: "synthetic-key")
    monkeypatch.setattr(main, "get_tts_engine", lambda *args, **kwargs: SimpleNamespace())
    window.translate_src.setText(str(tmp_path / "source.srt"))
    window.translate_dest.setText(str(tmp_path / "translated.srt"))
    window.translate_glossary.setPlainText("{}")
    getattr(window, action)()
    assert len(jobs) == 1
    callback = jobs[0][1]
    editor.clip_list.setCurrentRow(1)
    result = tmp_path / ("result.srt" if kind == "subtitle" else "result.wav")
    callback(result)
    assert getattr(editor, kind).text() == ""
    editor.clip_list.setCurrentRow(0)
    assert getattr(editor, kind).text() == str(result)
    # Removing and reimporting the same path creates a new clip lifetime.
    editor.remove_clip()
    editor.import_files([paths[0]])
    editor.clip_list.setCurrentRow(1)
    callback(tmp_path / "late-result")
    assert getattr(editor, kind).text() == ""


def test_result_without_selected_clip_is_safe(editor_window):
    window, editor, jobs, paths = editor_window
    editor.clear_clips()
    target = editor.generated_file_target()
    editor.import_files(paths)
    editor.attach_generated_file(target, Path("unassigned.srt"), "subtitle")
    assert editor.subtitle.text() == ""


def test_preview_time_maps_back_to_source_for_masks_and_trim(editor_window, monkeypatch, tmp_path):
    import douyinhehe.editor_workspace as workspace

    window, editor, jobs, paths = editor_window
    position = [500]
    monkeypatch.setattr(editor, "player", SimpleNamespace(
        stop=lambda: None, play=lambda: None, pause=lambda: None,
        position=lambda: position[0], setSource=lambda _: None,
        setPosition=lambda value: position.__setitem__(0, value)))
    editor.rights.setChecked(True)
    editor.source_duration = 20
    editor.trim_start.setValue(3)
    editor.trim_end.setValue(10)
    editor.render_preview()
    jobs.pop()[1](tmp_path / "preview.mp4")
    assert editor.current_seconds() == 3.5
    captured = []
    monkeypatch.setattr(workspace, "extract_preview_frame",
                        lambda *args, **kwargs: captured.append((args[0], kwargs["seconds"])))
    editor.show_mask_frame()
    jobs.pop()[0](lambda _: None)
    assert captured == [(paths[0], 3.5)]
    editor.restore_original()
    assert editor.current_seconds() == 0
    editor.clip_list.setCurrentRow(1)
    assert editor._playback_offset == 0


def wait_for_qt(condition, timeout_ms=3000):
    from PySide6.QtTest import QTest
    import time

    deadline = time.monotonic() + timeout_ms / 1000
    while not condition() and time.monotonic() < deadline:
        QTest.qWait(5)
    assert condition()


def test_manifest_cancellation_runs_through_real_qt_worker(editor_window, monkeypatch, tmp_path):
    import threading
    import time
    from concurrent.futures import CancelledError
    from PySide6.QtCore import QThread
    import douyinhehe.controllers.batch as batch

    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window, "job", MainWindow.job.__get__(window, MainWindow))
    started = threading.Event()
    threads = []

    def generate(folder, target, *, rights_confirmed, progress, cancelled):
        threads.append(QThread.currentThread())
        started.set()
        progress("50% · video.mp4")
        deadline = time.monotonic() + 3
        while not cancelled() and time.monotonic() < deadline:
            time.sleep(0.005)
        assert cancelled(), "The cancel button must reach the background operation."
        raise CancelledError()

    monkeypatch.setattr(batch, "create_local_manifest", generate)
    window.local_folder.setText(str(tmp_path))
    window.local_rights.setChecked(True)
    window.local_manifest_button.click()
    wait_for_qt(started.is_set)
    wait_for_qt(lambda: window.manifest_progress.value() == 50)
    assert not window.local_manifest_button.isEnabled()
    assert threads[0] != QApplication.instance().thread()
    window.manifest_cancel.click()
    wait_for_qt(lambda: not window.jobs.workers)
    assert window.local_manifest_button.isEnabled()
    assert window.enqueue_manifest_button.isEnabled()
    assert not window.manifest_cancel.isEnabled()
    assert window.batch_controller._cancel is None
    assert "Đã hủy" in window.logs.toPlainText()


def test_worker_traceback_is_retained_and_redacted(editor_window, monkeypatch):
    from douyinhehe.logging_support import log_path
    import douyinhehe.workers as workers

    window, editor, jobs, paths = editor_window
    dialogs = []
    monkeypatch.setattr(workers.QMessageBox, "warning", lambda *args: dialogs.append(args))

    def explode(report):
        raise RuntimeError("api_key=SUPER_SECRET_VALUE")

    window.jobs.submit("Synthetic failure", explode)
    wait_for_qt(lambda: not window.jobs.workers)
    content = log_path().read_text(encoding="utf-8")
    assert "Traceback" in content and "explode" in content and "RuntimeError" in content
    assert "SUPER_SECRET_VALUE" not in content
    assert dialogs and "SUPER_SECRET_VALUE" not in str(dialogs)


def test_render_queue_keeps_general_io_responsive(editor_window):
    import threading

    window, editor, jobs, paths = editor_window
    started = threading.Event()
    release = threading.Event()
    ordinary_done = []
    render_done = []
    callback_threads = []
    from PySide6.QtCore import QThread

    def render(report):
        started.set()
        assert release.wait(3)
        return "render"

    def done(value):
        callback_threads.append(QThread.currentThread())
        render_done.append(value)

    window.jobs.submit("render one", render, done, resource="render")
    window.jobs.submit("render two", lambda report: "second", done, resource="render")
    wait_for_qt(started.is_set)
    window.jobs.submit("ordinary I/O", lambda report: 123, ordinary_done.append)
    try:
        wait_for_qt(lambda: ordinary_done == [123])
        assert not render_done
        assert window.jobs.pools["render"].maxThreadCount() == 1
        assert window.jobs.pools["asr"].maxThreadCount() == 1
    finally:
        release.set()
    wait_for_qt(lambda: not window.jobs.workers)
    assert render_done == ["render", "second"]
    assert all(thread == QApplication.instance().thread() for thread in callback_threads)


def test_voice_generation_keeps_each_clip_asset_and_protects_chosen_paths(editor_window, monkeypatch, tmp_path):
    import douyinhehe.controllers.subtitles as subtitles

    window, editor, jobs, paths = editor_window
    class Engine:
        def synthesize(self, text, target):
            target.write_text(text, encoding="utf-8")
            return target
    monkeypatch.setattr(subtitles, "get_tts_engine", lambda *args, **kwargs: Engine())
    hint = tmp_path / "voice.wav"
    window.voice_dest.setText(str(hint))
    window.voice_text.setPlainText("Clip A")
    window.on_voice()
    task, done = jobs[-1]
    first = task(lambda _: None)
    done(first)
    editor.clip_list.setCurrentRow(1)
    window.voice_text.setPlainText("Clip B")
    # Even explicitly choosing A's asset as the output hint must preserve A.
    window.voice_dest.setText(str(first.path))
    window.on_voice()
    task, done = jobs[-1]
    second = task(lambda _: None)
    done(second)
    assert first.path.read_text(encoding="utf-8") == "Clip A"
    assert second.path.read_text(encoding="utf-8") == "Clip B"
    editor.clip_list.setCurrentRow(0)
    assert editor.voice.text() == str(first.path)
    assert editor._capture_edit_state().voice_asset == first


def test_old_generation_cannot_replace_a_newer_result(editor_window, monkeypatch, tmp_path):
    import douyinhehe.controllers.subtitles as subtitles

    window, editor, jobs, paths = editor_window
    class Engine:
        def synthesize(self, text, target):
            target.write_text(text)
            return target
    monkeypatch.setattr(subtitles, "get_tts_engine", lambda *args, **kwargs: Engine())
    window.voice_dest.setText(str(tmp_path / "voice.wav"))
    window.voice_text.setPlainText("old")
    window.on_voice()
    old_task, old_done = jobs[-1]
    window.voice_text.setPlainText("new")
    window.on_voice()
    new_task, new_done = jobs[-1]
    newest = new_task(lambda _: None)
    new_done(newest)
    old_done(old_task(lambda _: None))
    assert editor.voice.text() == str(newest.path)


def test_schedule_double_click_queues_only_one_submission(editor_window, monkeypatch):
    import json
    from PySide6.QtWidgets import QDialog
    import douyinhehe.controllers.publish as publishing

    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(publishing, "get_secret", lambda _: "synthetic-key")
    monkeypatch.setattr(publishing, "PublishReviewDialog", lambda *args: SimpleNamespace(
        exec=lambda: QDialog.DialogCode.Accepted))
    window.postiz_file.setText(str(paths[0]))
    window.postiz_caption.setPlainText("Nguồn video được cấp phép")
    window.postiz_advanced.setChecked(True)
    window.postiz_integrations.setPlainText(json.dumps([
        {"id": "channel", "provider": "youtube", "settings": {"__type": "youtube"}}]))
    window.postiz_review.setChecked(True)
    window.on_schedule()
    window.on_schedule()
    assert len(jobs) == 1
    assert not window.schedule_button.isEnabled()
    jobs[0][1]({"submission_id": "test", "provider_ids": ["post"]})
    assert window.schedule_button.isEnabled()


def test_task_summary_does_not_hide_an_active_render(editor_window, monkeypatch):
    import threading

    window, editor, jobs, paths = editor_window
    release = threading.Event()
    started = threading.Event()
    def render(report):
        started.set()
        assert release.wait(3)
    window.jobs.submit("Render", render, resource="render")
    wait_for_qt(started.is_set)
    window.jobs.submit("Metadata", lambda report: 123)
    try:
        wait_for_qt(lambda: any(record.title == "Metadata" and record.state == "succeeded"
                               for record in window.jobs.records.values()))
        window.log("✓ Metadata: hoàn tất")
        assert "1 đang xử lý" in window.session_status.text()
        assert window.editor_workspace.cancel_render.isEnabled()
    finally:
        release.set()
    wait_for_qt(lambda: not window.jobs.workers)


def test_batch_yields_to_a_waiting_preview_between_clips(editor_window, monkeypatch):
    import threading
    import douyinhehe.controllers.batch as batch

    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window, "job", MainWindow.job.__get__(window, MainWindow))
    started, release = threading.Event(), threading.Event()
    order = []
    def run(store, target, progress, *, max_jobs):
        assert max_jobs == 1
        index = sum(item.startswith("batch") for item in order) + 1
        order.append(f"batch {index}")
        if index == 1:
            started.set()
            assert release.wait(3)
        return {"done": 1, "failed": 0, "pending": 3 - index}
    monkeypatch.setattr(batch, "run_queue", run)
    window.on_batch_run()
    wait_for_qt(started.is_set)
    window.job("Preview", lambda report: order.append("preview"), resource="render", priority=10)
    release.set()
    wait_for_qt(lambda: not window.jobs.workers)
    assert order == ["batch 1", "preview", "batch 2", "batch 3"]
    assert window.batch_run.isEnabled()


def test_project_roundtrip_and_unsaved_close_warning(editor_window, monkeypatch, tmp_path):
    from PySide6.QtGui import QCloseEvent
    from PySide6.QtWidgets import QFileDialog, QMessageBox

    window, editor, jobs, paths = editor_window
    project = tmp_path / "saved.dhproject.json"
    editor.brightness.setValue(0.2)
    editor.trim_start.setValue(2)
    editor.trim_end.setValue(5)
    editor._project_path = project
    assert editor.is_dirty and editor.save_project()
    task, done = jobs[-1]
    done(task(lambda _: None))
    assert not editor.is_dirty
    editor.brightness.setValue(0.3)
    monkeypatch.setattr(QMessageBox, "question", lambda *args: QMessageBox.StandardButton.Cancel)
    event = QCloseEvent()
    window.closeEvent(event)
    assert not event.isAccepted()
    monkeypatch.setattr(QFileDialog, "getOpenFileName", lambda *args: (str(project), ""))
    monkeypatch.setattr(QMessageBox, "question", lambda *args: QMessageBox.StandardButton.Discard)
    editor.open_project()
    task, done = jobs[-1]
    done(task(lambda _: None))
    assert abs(editor.brightness.value() - 0.2) < 0.001
    assert editor.trim_start.value() == 2 and not editor.is_dirty


@pytest.mark.parametrize("query,page", [("kiểm tra video", 8), ("batch video", 7), ("giọng đọc", 3),
                                        ("tts", 3), ("studio", 2), ("lên lịch", 5)])
def test_search_prefers_specific_page_names(editor_window, query, page):
    window, editor, jobs, paths = editor_window
    window.find_page.setText(query)
    window._navigate_from_search()
    assert window.nav.currentRow() == page


@pytest.mark.parametrize("mode", ["dark", "light"])
@pytest.mark.parametrize("size", [(1080, 700), (1280, 720), (1450, 900)])
def test_studio_controls_fit_and_inspector_scrolls(editor_window, mode, size):
    from PySide6.QtWidgets import QPushButton, QScrollArea
    from douyinhehe.ui_theme import PALETTES

    window, editor, jobs, paths = editor_window
    window.theme_mode = mode
    window._apply_theme()
    window.resize(*size)
    window.nav.setCurrentRow(2)
    window.show()
    QApplication.processEvents()
    assert (window.width(), window.height()) == size
    for button in (editor.add_button, editor.preview_button, editor.export_one_button,
                   editor.save_project_button, editor.open_project_button):
        position = button.mapTo(window, button.rect().center())
        assert window.rect().contains(position)
        assert button.width() >= button.fontMetrics().horizontalAdvance(button.text()) + 12
    scroll = editor.inspector.widget(0)
    assert isinstance(scroll, QScrollArea)
    reset = next(button for button in editor.findChildren(QPushButton) if "Đặt lại màu" in button.text())
    scroll.ensureWidgetVisible(reset)
    QApplication.processEvents()
    assert scroll.viewport().rect().contains(reset.mapTo(scroll.viewport(), reset.rect().center()))
    for page in range(window.pages.count()):
        window.nav.setCurrentRow(page)
        QApplication.processEvents()
        import os
        from pathlib import Path
        if directory := os.environ.get("UI_AUDIT_SCREENSHOTS"):
            output = Path(directory)
            output.mkdir(parents=True, exist_ok=True)
            assert window.grab().save(str(output / f"{mode}-{size[0]}x{size[1]}-page{page}.png"))
        for area in window.findChildren(QScrollArea):
            if area.viewport().isVisible() and area.viewport().objectName() == "pageViewport":
                # Sample the empty top-left layout margin, not text moved to the
                # corner by ensureWidgetVisible() under Windows scroll metrics.
                area.horizontalScrollBar().setValue(0)
                area.verticalScrollBar().setValue(0)
                QApplication.processEvents()
                actual = area.viewport().grab().toImage().pixelColor(2, 2).name().upper()
                assert actual == PALETTES[mode]["canvas"], (page, area.widget().objectName(), actual)


def test_channel_forms_build_provider_settings_without_editing_json(editor_window):
    from PySide6.QtCore import Qt

    window, editor, jobs, paths = editor_window
    window.channel_settings.set_channels([{
        "id": "youtube-channel", "name": "My channel", "identifier": "youtube",
        "schema": {"required": ["title", "type"], "properties": {
            "title": {"type": "string", "minLength": 1, "maxLength": 100},
            "type": {"type": "string", "enum": ["private", "unlisted", "public"]}}}}])
    window.channel_settings.list.item(0).setCheckState(Qt.CheckState.Checked)
    with pytest.raises(ValueError):
        window.channel_settings.selected()
    form = window.channel_settings.forms[0]
    form.controls["title"][0].setText("Review")
    form.controls["type"][0].setCurrentIndex(1)
    selected = window.channel_settings.selected()
    assert selected[0]["settings"] == {"__type": "youtube", "title": "Review", "type": "private"}


def test_large_affiliate_report_uses_paged_model_and_summary(editor_window, tmp_path):
    window, editor, jobs, paths = editor_window
    report = tmp_path / "report.csv"
    with report.open("w", encoding="utf-8") as stream:
        stream.write("campaign,video_id,platform,views,clicks,orders,commission\n")
        for index in range(5000):
            stream.write(f"campaign,{index},youtube,100,10,1,2\n")
    window.affiliate_report.setText(str(report))
    window.on_affiliate_report()
    task, done = jobs[-1]
    done(task(lambda _: None))
    assert window.report_table.model.rowCount() == 50
    assert len(window.report_table.model.records) == 5000
    assert "5000 nhóm" in window.report_summary.text()
    window.report_table.next.click()
    assert window.report_table.model.offset == 50


@pytest.mark.parametrize("mode", ["dark", "light"])
def test_disabled_primary_action_is_visibly_distinct(editor_window, mode):
    window, editor, jobs, paths = editor_window
    window.theme_mode = mode
    window._apply_theme()
    window.nav.setCurrentRow(2)
    window.show()
    button = editor.export_one_button
    button.setEnabled(True)
    QApplication.processEvents()
    enabled = button.grab().toImage().pixelColor(10, 10).name()
    button.setEnabled(False)
    QApplication.processEvents()
    disabled = button.grab().toImage().pixelColor(10, 10).name()
    assert enabled != disabled


def test_close_waits_for_active_work_to_cancel(editor_window, monkeypatch):
    import threading
    import time
    from PySide6.QtGui import QCloseEvent
    from PySide6.QtWidgets import QMessageBox
    from douyinhehe.tasks import check_cancelled

    window, editor, jobs, paths = editor_window
    editor.mark_saved()
    window.show()
    started = threading.Event()
    def work(report):
        started.set()
        while True:
            check_cancelled()
            time.sleep(0.01)
    window.jobs.submit("Long work", work)
    wait_for_qt(started.is_set)
    monkeypatch.setattr(QMessageBox, "question", lambda *args: QMessageBox.StandardButton.Yes)
    event = QCloseEvent()
    window.closeEvent(event)
    assert not event.isAccepted()
    wait_for_qt(lambda: not window.jobs.workers)
    wait_for_qt(lambda: not window.isVisible())


def test_batch_cancel_after_clip_finishes_does_not_start_another(editor_window, monkeypatch):
    import threading
    import douyinhehe.controllers.batch as batch

    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window, "job", MainWindow.job.__get__(window, MainWindow))
    started, release = threading.Event(), threading.Event()
    calls = []
    def run(*args, **kwargs):
        calls.append(1)
        started.set()
        assert release.wait(3)
        return {"done": 1, "failed": 0, "pending": 10}
    monkeypatch.setattr(batch, "run_queue", run)
    window.on_batch_run()
    wait_for_qt(started.is_set)
    window.jobs.cancel_resource("batch")
    release.set()
    wait_for_qt(lambda: not window.jobs.workers)
    assert calls == [1]
    assert window.batch_run.isEnabled()


@pytest.mark.parametrize('cancel_clip', [1, 2])
def test_export_all_cancel_stops_loop_and_preserves_typed_partial_result(editor_window, monkeypatch, cancel_clip):
    from concurrent.futures import CancelledError
    from PySide6.QtWidgets import QMessageBox
    import douyinhehe.editor_workspace as workspace
    from douyinhehe.editor_ops import ExportResult
    from douyinhehe.tasks import TaskCancelled

    window, editor, jobs, paths = editor_window
    editor.rights.setChecked(True)
    monkeypatch.setattr(QMessageBox, 'question', lambda *args: QMessageBox.StandardButton.Yes)
    calls = []
    def render(source, target, preset, progress):
        calls.append(source)
        if len(calls) == cancel_clip:
            raise CancelledError()
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b'complete export')
        return target
    monkeypatch.setattr(workspace, 'render_video', render)
    editor.export(batch=True)
    task, done = jobs[-1]
    with pytest.raises(TaskCancelled) as error:
        task(lambda _: None)
    partial = error.value.partial_result
    assert isinstance(partial, ExportResult)
    assert len(calls) == cancel_clip
    assert len(partial.outputs) == cancel_clip - 1
    assert partial.failures == ()
    assert all(file.is_file() for file in partial.outputs)


def test_worker_marks_partial_export_cancelled_and_shows_retained_output(editor_window, monkeypatch):
    from concurrent.futures import CancelledError
    from PySide6.QtWidgets import QMessageBox
    import douyinhehe.editor_workspace as workspace
    from douyinhehe.editor_ops import ExportResult

    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window, 'job', MainWindow.job.__get__(window, MainWindow))
    editor.rights.setChecked(True)
    monkeypatch.setattr(QMessageBox, 'question', lambda *args: QMessageBox.StandardButton.Yes)
    monkeypatch.setattr(QMessageBox, 'information', lambda *args: pytest.fail('cancel reported success'))
    monkeypatch.setattr(QMessageBox, 'warning', lambda *args: pytest.fail('cancel reported failure'))
    calls = []
    def render(source, target, preset, progress):
        calls.append(source)
        if len(calls) == 2:
            raise CancelledError()
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(b'complete export')
        return target
    monkeypatch.setattr(workspace, 'render_video', render)
    editor.export(batch=True)
    wait_for_qt(lambda: not window.jobs.workers)
    record = next(record for record in window.jobs.records.values() if record.resource == 'render')
    assert record.state == 'cancelled'
    assert isinstance(record.partial_result, ExportResult)
    assert len(record.partial_result.outputs) == 1
    assert editor.open_output_button.isEnabled()
    assert 'Đã giữ 1 MP4' in editor.status_label.text()


def test_geometry_change_invalidates_frame_masks_and_late_ocr(editor_window, monkeypatch, tmp_path):
    from PySide6.QtGui import QImage, QColor
    from PySide6.QtWidgets import QMessageBox
    from douyinhehe.studio_engine import MaskRegion

    window, editor, jobs, paths = editor_window
    frame = tmp_path / 'frame.png'
    image = QImage(360, 640, QImage.Format.Format_RGB32)
    image.fill(QColor('blue'))
    assert image.save(str(frame))
    editor.show_mask_frame()
    old_ready = jobs[-1][1]
    old_ready(frame)
    old_context = editor._frame_context
    editor.canvas.set_regions((MaskRegion(.1,.1,.2,.2),))
    editor.detect_subtitles()
    ocr_ready = jobs[-1][1]
    editor.output_size_combo.setCurrentIndex(2)
    editor.fit.setCurrentIndex(editor.fit.findData('pad'))
    assert editor._frame is None and editor._frame_context is None
    assert editor.canvas.regions() == () and editor.canvas._image.isNull()
    monkeypatch.setattr(QMessageBox, 'information', lambda *args: pytest.fail('stale OCR was applied'))
    old_ready(frame)
    ocr_ready(((MaskRegion(.2,.2,.2,.2),), 'old OCR'))
    assert editor._frame is None and editor.canvas.regions() == ()
    editor.show_mask_frame()
    context = editor._frame_context
    assert context != old_context and context.output_size == (1280,720) and context.fit == 'pad'
    jobs[-1][1](frame)
    assert editor._frame == frame
    editor.clip_list.setCurrentRow(1)
    editor.clip_list.setCurrentRow(0)
    assert editor.canvas.regions() == ()


def test_old_receipt_can_be_paged_filtered_searched_and_selected(editor_window):
    import json
    window, editor, jobs, paths = editor_window
    def finish_page():
        task, done = jobs[-1]
        done(task(lambda _: None))
    identifiers = []
    for index in range(121):
        row, created = window.store.begin_submission(f'request-{index}', {'scheduled_at': '2030-01-01T00:00:00Z'})
        window.store.update_submission(row['id'], 'unknown' if index == 0 else 'accepted',
            {'provider_ids': [f'post-{index}']}, owner_token=row['owner_token'])
        identifiers.append(row['id'])
    # Make ordering deterministic, including the one unresolved row older than 100 sends.
    with window.store._connect() as conn:
        conn.execute("UPDATE publishing_submissions SET updated_at='2000-01-01' WHERE id=?", (identifiers[0],))
    window.publish_controller.refresh_receipts(reset=True)
    finish_page()
    table = window.publication_receipts
    assert table.model.rowCount() == 50 and len(table.model.records) == 51
    table.next.click()
    finish_page()
    assert table.page == 1
    table.next.click()
    finish_page()
    assert table.page == 2 and any(row['id'] == identifiers[0] for row in table.model.records)
    window.receipt_status.setCurrentIndex(window.receipt_status.findData('unresolved'))
    finish_page()
    assert table.page == 0 and table.model.rowCount() == 1
    table.view.selectRow(0)
    assert table.selected_record()['id'] == identifiers[0]
    window.receipt_search.setText(identifiers[0][:12])
    window.publish_controller.refresh_receipts(reset=True)
    finish_page()
    assert table.model.rowCount() == 1 and table.model.records[0]['id'] == identifiers[0]
    assert json.loads(table.model.records[0]['request_json'])['scheduled_at']
    window.receipt_search.setText('absent')
    window.publish_controller.refresh_receipts(reset=True)
    finish_page()
    assert table.model.rowCount() == 0


@pytest.mark.parametrize('mode', ['dark','light'])
def test_error_status_has_error_severity_and_colour(editor_window, mode):
    from PySide6.QtGui import QPalette
    from douyinhehe.tasks import TaskRecord
    from douyinhehe.ui_theme import PALETTES
    window, editor, jobs, paths = editor_window
    window.theme_mode = mode
    window._apply_theme()
    record = TaskRecord('Failed')
    record.state = 'failed'
    window.jobs.records[record.id] = record
    window._refresh_task_status()
    window.show()
    QApplication.processEvents()
    assert window.session_status.property('severity') == 'error'
    assert window.session_status.palette().color(QPalette.ColorRole.WindowText).name().upper() == PALETTES[mode]['error']


def test_progress_bursts_are_coalesced_and_update_only_task_row(editor_window, monkeypatch):
    import threading
    window, editor, jobs, paths = editor_window
    changed, progress, resets = [], [], []
    window.jobs.changed.connect(lambda: changed.append(1))
    window.jobs.progress_changed.connect(progress.append)
    window.task_table.model.modelReset.connect(lambda: resets.append(1))
    started, release = threading.Event(), threading.Event()
    def task(report):
        started.set()
        assert release.wait(3)
        for i in range(10000):
            report(f'{i}/10000')
        return 1
    record = window.jobs.submit('Noisy progress', task)
    wait_for_qt(started.is_set)
    before = len(resets)
    release.set()
    wait_for_qt(lambda: not window.jobs.workers)
    assert record.progress == '9999/10000'
    assert len(progress) <= 3 and len(changed) <= 3
    assert len(resets) == before  # Existing task rows use dataChanged, including terminal state.


def test_slow_project_save_runs_off_ui_and_keeps_new_edits_dirty(editor_window, monkeypatch, tmp_path):
    import threading
    import time
    from PySide6.QtCore import QTimer
    import douyinhehe.editor_workspace as workspace

    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window, 'job', MainWindow.job.__get__(window, MainWindow))
    editor._project_path = tmp_path / 'project.json'
    original = workspace.save_project
    started, release = threading.Event(), threading.Event()
    threads = []
    def slow_save(path, snapshot):
        threads.append(threading.get_ident())
        started.set()
        assert release.wait(3)
        original(path, snapshot)
    monkeypatch.setattr(workspace, 'save_project', slow_save)
    ticks = []
    timer = QTimer()
    timer.setInterval(10)
    timer.timeout.connect(lambda: ticks.append(time.monotonic()))
    timer.start()
    assert editor.save_project()
    wait_for_qt(started.is_set)
    try:
        editor.brightness.setValue(.2)
        wait_for_qt(lambda: len(ticks) >= 3)
        assert editor.is_dirty and editor._saving_project
    finally:
        release.set()
    wait_for_qt(lambda: not window.jobs.workers)
    timer.stop()
    assert threads == [threads[0]] and threads[0] != threading.get_ident()
    assert editor.is_dirty and editor._project_path.is_file()


def test_close_discard_decision_is_not_repeated_after_cancelling(editor_window, monkeypatch):
    import time
    import threading
    from PySide6.QtGui import QCloseEvent
    from PySide6.QtWidgets import QMessageBox
    from douyinhehe.tasks import check_cancelled

    window, editor, jobs, paths = editor_window
    editor.brightness.setValue(.2)
    started = threading.Event()
    def task(report):
        started.set()
        while True:
            check_cancelled()
            time.sleep(.01)
    window.jobs.submit('Long work', task)
    wait_for_qt(started.is_set)
    questions = []
    def answer(parent, title, *args):
        questions.append(title)
        if title == 'Project chưa lưu':
            assert questions.count(title) == 1
            return QMessageBox.StandardButton.Discard
        return QMessageBox.StandardButton.Yes
    monkeypatch.setattr(QMessageBox, 'question', answer)
    window.show()
    window.closeEvent(QCloseEvent())
    wait_for_qt(lambda: not window.jobs.workers)
    wait_for_qt(lambda: not window.isVisible())
    assert questions == ['Project chưa lưu', 'Tác vụ đang hoạt động']


def test_close_waits_for_async_save_before_accepting(editor_window, monkeypatch, tmp_path):
    from PySide6.QtWidgets import QMessageBox
    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window, 'job', MainWindow.job.__get__(window, MainWindow))
    editor._project_path = tmp_path / 'project.json'
    editor.brightness.setValue(.2)
    questions = []
    def answer(parent, title, *args):
        questions.append(title)
        return QMessageBox.StandardButton.Save
    monkeypatch.setattr(QMessageBox, 'question', answer)
    window.show()
    window.close()
    wait_for_qt(lambda: not window.jobs.workers)
    wait_for_qt(lambda: not window.isVisible())
    assert editor._project_path.exists() and not editor.is_dirty
    assert questions == ['Project chưa lưu']


def test_last_progress_is_flushed_while_worker_waits(editor_window):
    import threading
    import time
    window, editor, jobs, paths = editor_window
    release, pending = threading.Event(), threading.Event()
    def task(report):
        report('0%')
        report('50%')
        pending.set()
        assert release.wait(3)
    record = window.jobs.submit('Waiting', task)
    try:
        wait_for_qt(pending.is_set)
        start = time.monotonic()
        wait_for_qt(lambda: record.progress == '50%', timeout_ms=1000)
        assert time.monotonic() - start < .5
        assert record.active
    finally:
        release.set()
    wait_for_qt(lambda: not window.jobs.workers)


def test_failed_save_does_not_close_or_forget_dirty_state(editor_window, monkeypatch, tmp_path):
    from PySide6.QtWidgets import QMessageBox
    from douyinhehe.app import ClosePhase
    import douyinhehe.editor_workspace as workspace
    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window, 'job', MainWindow.job.__get__(window, MainWindow))
    editor._project_path = tmp_path / 'project.json'
    editor.brightness.setValue(.2)
    monkeypatch.setattr(QMessageBox, 'question', lambda *args: QMessageBox.StandardButton.Save)
    monkeypatch.setattr(QMessageBox, 'warning', lambda *args: None)
    def fail(path, payload):
        raise OSError('disk unavailable')
    monkeypatch.setattr(workspace, 'save_project', fail)
    window.show()
    window.close()
    wait_for_qt(lambda: not window.jobs.workers)
    assert window.isVisible() and editor.is_dirty
    assert window._close_phase == ClosePhase.IDLE
    assert not editor._saving_project and editor.save_project_button.isEnabled()


def test_rapidocr_button_executes_worker_and_displays_local_result(editor_window, monkeypatch):
    from types import SimpleNamespace
    from PySide6.QtWidgets import QPushButton, QMessageBox
    import douyinhehe.ocr_support as ocr
    window, editor, jobs, paths = editor_window
    calls, messages = [], []
    def inspect():
        calls.append(True)
        return SimpleNamespace(ready=True,message='Bundled OCR models verified')
    monkeypatch.setattr(ocr,'check_ocr_assets',inspect)
    monkeypatch.setattr(QMessageBox,'information',lambda *args:messages.append(args))
    button=next(button for button in window.findChildren(QPushButton) if 'KIỂM TRA RAPIDOCR OFFLINE' in button.text())
    button.click()
    assert len(jobs)==1 and not calls
    task,done=jobs[-1]
    done(task(lambda _:None))
    assert calls==[True] and messages and 'Bundled OCR models verified' in str(messages)


def test_ui_action_reports_pre_worker_error_once_and_redacts_secret(editor_window, monkeypatch):
    window, editor, jobs, paths = editor_window
    errors=[]
    monkeypatch.setattr(window,'alert',errors.append)
    def broken():
        raise ModuleNotFoundError('api_key=SECRET_FIXTURE')
    monkeypatch.setattr(window.settings_controller,'on_ocr_check',broken)
    window.on_ocr_check()
    assert len(errors)==1 and 'ModuleNotFoundError' in errors[0]
    assert 'SECRET_FIXTURE' not in errors[0]
    assert not jobs


def test_nullable_integer_schema_returns_int_not_float(editor_window):
    from douyinhehe.channel_settings import SettingsForm
    form=SettingsForm({'required':['count'], 'properties':{
        'count':{'type':['integer','null'],'minimum':0,'maximum':10},
        'optional':{'type':['integer','null']}}})
    form.controls['count'].control.setValue(1)
    values=form.values()
    assert type(values['count']) is int and values['count']==1
    assert 'optional' not in values


def test_cta_counter_preview_and_invalid_export_feedback(editor_window):
    window, editor, jobs, paths = editor_window
    editor.cta.setText('Mua sản phẩm trong trang kênh, đọc mô tả trước khi đặt hàng. '*2)
    editor._update_cta_preview()
    assert '/140 ký tự' in editor.cta_feedback.text()
    assert editor.cta_preview.pixmap() and not editor.cta_preview.pixmap().isNull()
    assert editor._cta_valid
    editor.cta.setText('W'*141)
    editor._update_cta_preview()
    assert '141/140' in editor.cta_feedback.text()
    assert editor.cta_feedback.property('severity')=='error'
    assert not editor.export_one_button.isEnabled()
    editor.cta.setText('Mua ngay')
    editor._update_cta_preview()
    assert editor.export_one_button.isEnabled()


def test_header_keeps_ready_status_on_one_line_at_1080(editor_window):
    window, editor, jobs, paths = editor_window
    window.resize(1080,700)
    window.show()
    QApplication.processEvents()
    label=window.session_status
    assert not label.wordWrap()
    assert label.width() >= label.fontMetrics().horizontalAdvance(label.text())
    assert window.find_page.width() >= 80
    assert window.width()==1080


def test_clip_library_grows_for_multiple_clips_and_can_be_resized(editor_window, tmp_path):
    window, editor, jobs, paths = editor_window
    window.resize(1080,700)
    window.nav.setCurrentRow(2)
    window.show()
    QApplication.processEvents()
    before=editor.clip_list.height()
    more=[]
    for i in range(10):
        path=tmp_path/f'clip-{i}.mp4'
        path.write_bytes(b'fixture')
        more.append(path)
    editor.import_files(more)
    QApplication.processEvents()
    assert editor.clip_list.height()>72 and editor.clip_list.height()>before
    total=sum(editor.library_splitter.sizes())
    editor.library_splitter.setSizes([total//2,total-total//2])
    QApplication.processEvents()
    assert editor.clip_list.height()>72
    editor.clip_list.setCurrentRow(11)
    assert editor.source==more[-1]


def test_receipt_worker_discards_stale_filter_results_and_disables_old_selection(editor_window, monkeypatch):
    window, editor, jobs, paths = editor_window
    def rows(limit, *, offset=0, status='', submission_id=''):
        return [{'id':status or 'all','receipt_json':'{}','request_json':'{}','status':status}]
    monkeypatch.setattr(window.store,'submissions',rows)
    window.publish_controller.refresh_receipts(reset=True)
    first_task,first_done=jobs[-1]
    first_result=first_task(lambda _:None)
    window.receipt_status.setCurrentIndex(window.receipt_status.findData('unknown'))
    new_task,new_done=jobs[-1]
    new_done(new_task(lambda _:None))
    table=window.publication_receipts
    table.view.selectRow(0)
    assert table.selected_record()['id']=='unknown'
    first_done(first_result)
    assert table.model.records[0]['id']=='unknown'
    window.publish_controller.refresh_receipts()
    assert table.selected_record() is None and not table.view.isEnabled()
    task,done=jobs[-1]
    done(task(lambda _:None))
    assert table.selected_record()['id']=='unknown'


def test_receipt_query_and_decode_run_off_ui_thread(editor_window, monkeypatch):
    import threading
    import time
    from PySide6.QtCore import QTimer
    window, editor, jobs, paths = editor_window
    monkeypatch.setattr(window,'job',MainWindow.job.__get__(window,MainWindow))
    started,release=threading.Event(),threading.Event()
    threads=[]
    def query(*args,**kwargs):
        threads.append(threading.get_ident())
        started.set()
        assert release.wait(3)
        return [{'id':'fixture','receipt_json':'{}','request_json':'{}'}]
    monkeypatch.setattr(window.store,'submissions',query)
    ticks=[]
    timer=QTimer()
    timer.setInterval(10)
    timer.timeout.connect(lambda:ticks.append(time.monotonic()))
    timer.start()
    window.publish_controller.refresh_receipts(reset=True)
    try:
        wait_for_qt(started.is_set)
        wait_for_qt(lambda:len(ticks)>=3)
        assert not window.publication_receipts.view.isEnabled()
    finally:
        release.set()
    wait_for_qt(lambda:not window.jobs.workers)
    timer.stop()
    assert threads and threads[0]!=threading.get_ident()
    assert window.publication_receipts.model.records[0]['id']=='fixture'


def test_products_use_bounded_sql_pages_in_table(editor_window):
    window, editor, jobs, paths = editor_window
    with window.store._connect() as connection:
        connection.executemany("INSERT INTO products(name,niche,affiliate_url,campaign,created_at) VALUES(?,?,?,?,?)",
            [(f'Product {i}','Nhà bếp','https://shop.test/item','campaign','2026') for i in range(121)])
    window.refresh_products()
    task,done=jobs[-1]
    done(task(lambda _:None))
    table=window.products_view
    assert table.model.rowCount()==50 and len(table.model.records)==51
    table.next.click()
    task,done=jobs[-1]
    done(task(lambda _:None))
    assert table.page==1 and table.model.rowCount()==50
    table.next.click()
    task,done=jobs[-1]
    done(task(lambda _:None))
    assert table.page==2 and table.model.rowCount()==21


def test_current_receipt_error_is_reported_once_and_unblocks_table(editor_window,monkeypatch):
    from PySide6.QtWidgets import QMessageBox
    window,editor,jobs,paths=editor_window
    monkeypatch.setattr(window,'job',MainWindow.job.__get__(window,MainWindow))
    errors=[]
    monkeypatch.setattr(window,'alert',errors.append)
    monkeypatch.setattr(QMessageBox,'warning',lambda *args:pytest.fail('duplicate error dialog'))
    def broken(*args,**kwargs):
        raise ValueError('receipt fixture error')
    monkeypatch.setattr(window.store,'submissions',broken)
    window.publish_controller.refresh_receipts(reset=True)
    wait_for_qt(lambda:not window.jobs.workers)
    assert len(errors)==1
    assert window.publication_receipts.view.isEnabled()
    assert 'Không tải được' in window.publication_receipts.label.text()


def test_stale_receipt_error_after_filter_change_is_cancelled(editor_window,monkeypatch):
    import threading
    from PySide6.QtWidgets import QMessageBox
    window,editor,jobs,paths=editor_window
    monkeypatch.setattr(window,'job',MainWindow.job.__get__(window,MainWindow))
    started,release=threading.Event(),threading.Event()
    monkeypatch.setattr(QMessageBox,'warning',lambda *args:pytest.fail('stale error dialog'))
    monkeypatch.setattr(window,'alert',lambda *args:pytest.fail('stale error alert'))
    def read(*args,**kwargs):
        if not kwargs['status']:
            started.set()
            assert release.wait(3)
            raise ValueError('old query failed')
        return [{'id':'current','receipt_json':'{}','request_json':'{}'}]
    monkeypatch.setattr(window.store,'submissions',read)
    window.publish_controller.refresh_receipts(reset=True)
    wait_for_qt(started.is_set)
    try:
        window.receipt_status.setCurrentIndex(window.receipt_status.findData('unknown'))
        wait_for_qt(lambda: bool(window.publication_receipts.model.records))
    finally:
        release.set()
    wait_for_qt(lambda:not window.jobs.workers)
    assert window.publication_receipts.model.records[0]['id']=='current'
    assert any(record.state=='cancelled' for record in window.jobs.records.values())


def test_repeated_channel_load_does_not_multiply_the_request_window(editor_window,monkeypatch):
    window,editor,jobs,paths=editor_window
    monkeypatch.setattr(window.publish_controller,'_postiz_credentials',lambda:('fixture','https://api.postiz.com'))
    window.on_channels()
    window.on_channels()
    assert len(jobs)==1
    jobs[-1][1]([])
    window.on_channels()
    assert len(jobs)==2


@pytest.mark.parametrize('second_decision',['save','cancel','discard'])
def test_switch_project_rechecks_edits_made_during_background_save(editor_window,monkeypatch,tmp_path,second_decision):
    import json
    from PySide6.QtWidgets import QFileDialog,QMessageBox
    from douyinhehe.projects import save_project,state_to_dict
    window,editor,jobs,paths=editor_window
    project_a=tmp_path/'A.json'
    project_b=tmp_path/'B.json'
    editor._project_path=project_a
    editor.brightness.setValue(.2)
    state=editor._capture_edit_state()
    save_project(project_b,{'clips':[{'path':str(paths[1]),'state':state_to_dict(state)}]})
    monkeypatch.setattr(QFileDialog,'getOpenFileName',lambda *args:(str(project_b),''))
    answers=[QMessageBox.StandardButton.Save,{
        'save':QMessageBox.StandardButton.Save,'cancel':QMessageBox.StandardButton.Cancel,
        'discard':QMessageBox.StandardButton.Discard}[second_decision]]
    asked=[]
    def question(*args):
        asked.append(args[1])
        return answers.pop(0)
    monkeypatch.setattr(QMessageBox,'question',question)
    editor.open_project()
    read,loaded=jobs[-1]
    loaded(read(lambda _:None))
    assert editor._saving_project and 'Đang lưu' in editor.project_state_label.text()
    saving=editor.project_versions.saving
    write,written=jobs[-1]
    write(lambda _:None)
    editor.brightness.setValue(.4)
    written(None)
    QApplication.processEvents()
    assert len(asked)==2
    if second_decision=='save':
        assert editor._saving_project
        write,written=jobs[-1]
        written(write(lambda _:None))
        QApplication.processEvents()
        assert json.loads(project_a.read_text(encoding='utf-8'))['clips'][0]['state']['brightness']==.4
        assert editor._project_path==project_b and not editor.is_dirty
    elif second_decision=='cancel':
        assert editor._project_path==project_a and editor.is_dirty
        assert editor.brightness.value()==.4 and editor.sources==paths
        assert editor.project_versions.saved.revision==saving.revision
        assert editor.project_versions.capture(editor.project_payload()).revision>saving.revision
        assert json.loads(project_a.read_text(encoding='utf-8'))['clips'][0]['state']['brightness']==.2
    else:
        assert editor._project_path==project_b and not editor.is_dirty
        assert json.loads(project_a.read_text(encoding='utf-8'))['clips'][0]['state']['brightness']==.2


def test_project_open_late_result_cannot_replace_newer_project(editor_window,monkeypatch,tmp_path):
    from PySide6.QtWidgets import QFileDialog,QMessageBox
    from douyinhehe.projects import save_project,state_to_dict
    window,editor,jobs,paths=editor_window
    files=[]
    for index in (0,1):
        project=tmp_path/f'project-{index}.json'
        save_project(project,{'clips':[{'path':str(paths[index]),'state':state_to_dict(editor._capture_edit_state())}]})
        files.append(project)
    choices=iter(files)
    monkeypatch.setattr(QFileDialog,'getOpenFileName',lambda *args:(str(next(choices)),''))
    monkeypatch.setattr(QMessageBox,'question',lambda *args:QMessageBox.StandardButton.Discard)
    editor.open_project()
    task_a,done_a=jobs[-1]
    data_a=task_a(lambda _:None)
    editor.open_project()
    task_b,done_b=jobs[-1]
    done_b(task_b(lambda _:None))
    done_a(data_a)
    assert editor._project_path==files[1] and editor.sources==[paths[1]]


@pytest.mark.parametrize('same_path',[False,True])
def test_affiliate_report_only_accepts_latest_request_and_shows_provenance(editor_window,tmp_path,same_path):
    window,editor,jobs,paths=editor_window
    def write(path,campaign,views):
        path.write_text('campaign,video_id,platform,views,clicks,orders,commission\n'
            f'{campaign},video,youtube,{views},10,1,2\n',encoding='utf-8')
    first=tmp_path/'A.csv'
    second=first if same_path else tmp_path/'B.csv'
    write(first,'campaign-A',100)
    window.affiliate_report.setText(str(first))
    window.on_affiliate_report()
    task_a,done_a=jobs[-1]
    result_a=task_a(lambda _:None)
    write(second,'campaign-B',200)
    window.affiliate_report.setText(str(second))
    window.on_affiliate_report()
    task_b,done_b=jobs[-1]
    assert second.name in window.report_status.text()
    done_b(task_b(lambda _:None))
    done_a(result_a)
    assert window.report_table.model.records[0]['campaign']=='campaign-B'
    assert '200' in window.report_summary.text() and second.name in window.report_source.text()
    assert 'tải lúc' in window.report_source.text()
    assert 'Đã tổng hợp' in window.report_status.text()


def test_changing_report_path_invalidates_pending_result_without_starting_another(editor_window,tmp_path):
    window,editor,jobs,paths=editor_window
    source=tmp_path/'A.csv'
    source.write_text('campaign,video_id,platform,views,clicks,orders,commission\nA,v,youtube,10,1,1,1\n')
    window.affiliate_report.setText(str(source))
    window.on_affiliate_report()
    task,done=jobs[-1]
    result=task(lambda _:None)
    window.affiliate_report.setText(str(tmp_path/'B.csv'))
    done(result)
    assert not window.report_table.model.records
    assert 'B.csv' in window.report_status.text() and 'chưa tổng hợp' in window.report_status.text()


def test_source_library_is_sql_paged_and_latest_read_applies(editor_window,monkeypatch):
    window,editor,jobs,paths=editor_window
    with window.store._connect() as conn:
        conn.executemany('INSERT INTO sources(url,creator,evidence,commercial,derivative,platforms,created_at) VALUES(?,?,?,?,?,?,?)',
            [(f'local://source-{i}','','',1,1,'youtube','2026') for i in range(121)])
    window.refresh_sources()
    task,done=jobs[-1]
    done(task(lambda _:None))
    table=window.research_saved
    assert table.model.rowCount()==50 and len(table.model.records)==51
    for page in (1,2):
        table.next.click()
        task,done=jobs[-1]
        done(task(lambda _:None))
        assert table.page==page
    assert table.model.rowCount()==21


def test_batch_query_decode_and_counts_run_in_workers(editor_window,monkeypatch):
    import threading
    window,editor,jobs,paths=editor_window
    monkeypatch.setattr(window,'job',MainWindow.job.__get__(window,MainWindow))
    calls=[]
    def query(*args,**kwargs):
        calls.append(('rows',threading.get_ident()))
        return [{'id':1,'payload':'{"file":"video.mp4"}','status':'pending'}]
    def counts():
        calls.append(('counts',threading.get_ident()))
        return {'pending':1}
    monkeypatch.setattr(window.store,'render_jobs',query)
    monkeypatch.setattr(window.store,'render_counts',counts)
    window.refresh_batch()
    wait_for_qt(lambda:not window.jobs.workers)
    assert window.batch_view.model.records[0]['source_file']=='video.mp4'
    assert all(identity!=threading.get_ident() for _,identity in calls)
    assert sum(kind=='counts' for kind,_ in calls)==1
    window.batch_controller.refresh_batch(counts=False)
    wait_for_qt(lambda:not window.jobs.workers)
    assert sum(kind=='counts' for kind,_ in calls)==1


def test_export_dialogs_have_real_newlines(editor_window,monkeypatch):
    from PySide6.QtWidgets import QMessageBox
    from douyinhehe.editor_ops import ExportResult
    window,editor,jobs,paths=editor_window
    editor.rights.setChecked(True)
    messages=[]
    monkeypatch.setattr(QMessageBox,'question',lambda *args:(messages.append(args[2]) or QMessageBox.StandardButton.Yes))
    monkeypatch.setattr(QMessageBox,'information',lambda *args:messages.append(args[2]))
    editor.export(batch=True)
    done=jobs[-1][1]
    done(ExportResult((paths[0],)))
    assert len(messages)==2 and all('\n' in message and '\\n' not in message for message in messages)
