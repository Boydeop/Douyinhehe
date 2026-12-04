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
