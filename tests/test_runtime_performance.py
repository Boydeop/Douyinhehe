"""Check cache lifetimes, serialized inference, cancellation and atomic publication."""
from concurrent.futures import CancelledError, ThreadPoolExecutor
import hashlib
import json
from pathlib import Path
import sys
import threading
from types import ModuleType, SimpleNamespace

import pytest

from douyinhehe.file_ops import atomic_write_text, file_sha256


def test_hash_cancel_preserves_existing_manifest(tmp_path):
    from douyinhehe.batch import create_local_manifest

    clip = tmp_path / "video.mp4"
    clip.write_bytes(b"x" * (3 * 1024 * 1024))
    target = tmp_path / "manifest.json"
    target.write_text("prior manifest")
    cancelled = threading.Event()
    messages = []

    def report(message):
        messages.append(message)
        if "%" in message:
            cancelled.set()

    with pytest.raises(CancelledError):
        create_local_manifest(tmp_path, target, rights_confirmed=True,
                              progress=report, cancelled=cancelled.is_set)
    assert target.read_text() == "prior manifest"
    assert len(messages) >= 2
    assert not list(tmp_path.glob(".*.tmp"))
    assert file_sha256(clip) == hashlib.sha256(clip.read_bytes()).hexdigest()


def test_atomic_text_concurrent_writers_and_failed_publish(tmp_path, monkeypatch):
    import douyinhehe.file_ops as files

    target = tmp_path / "config.json"

    def write(index):
        return atomic_write_text(target, json.dumps({"writer": index, "payload": str(index) * 1000}))

    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(write, range(20)))
    saved = json.loads(target.read_text())
    assert saved["payload"] == str(saved["writer"]) * 1000
    before = target.read_bytes()

    def fail(*args):
        raise OSError("simulated unavailable destination")

    monkeypatch.setattr(files.os, "replace", fail)
    with pytest.raises(OSError):
        write(99)
    assert target.read_bytes() == before
    assert not list(tmp_path.glob(".*.tmp"))


def test_probe_cache_invalidates_and_returns_independent_results(tmp_path, monkeypatch):
    from douyinhehe import media

    media._cached_probe.cache_clear()
    source = tmp_path / "video.mp4"
    source.write_bytes(b"first")
    calls = []

    def probe(*args, **kwargs):
        calls.append(args)
        return SimpleNamespace(returncode=0, stdout=json.dumps({
            "streams": [{"codec_type": "video", "width": 320}]}))

    monkeypatch.setattr(media.subprocess, "run", probe)
    first = media.probe_video(source, ffprobe="mock-ffprobe")
    first["streams"][0]["width"] = 999
    assert media.probe_video(source, ffprobe="mock-ffprobe")["streams"][0]["width"] == 320
    assert len(calls) == 1
    source.write_bytes(b"changed and larger")
    media.probe_video(source, ffprobe="mock-ffprobe")
    assert len(calls) == 2
    replacement = tmp_path / "replacement"
    replacement.write_bytes(source.read_bytes())
    replacement.replace(source)
    media.probe_video(source, ffprobe="mock-ffprobe")
    assert len(calls) == 3
    assert media._cached_probe.cache_info().maxsize == 128
    media._cached_probe.cache_clear()


def test_whisper_reuse_and_lazy_inference_serialization(tmp_path, monkeypatch):
    from douyinhehe import subtitles

    subtitles._whisper_model.cache_clear()
    started = threading.Event()
    second_entered = threading.Event()
    release = threading.Event()
    created = []
    calls = []

    class Model:
        def __init__(self, name, **kwargs):
            created.append((name, kwargs))

        def transcribe(self, *args, **kwargs):
            def segments():
                calls.append(args)
                if len(calls) == 1:
                    started.set()
                    assert release.wait(3)
                else:
                    second_entered.set()
                yield SimpleNamespace(start=0, end=1, text="你好")
            return segments(), None

    module = ModuleType("faster_whisper")
    module.WhisperModel = Model
    monkeypatch.setitem(sys.modules, "faster_whisper", module)
    try:
        with ThreadPoolExecutor(max_workers=2) as pool:
            first = pool.submit(subtitles.transcribe_to_srt, Path("source.mp4"), tmp_path / "first.srt")
            assert started.wait(3)
            second = pool.submit(subtitles.transcribe_to_srt, Path("source.mp4"), tmp_path / "second.srt")
            try:
                assert not second_entered.wait(0.1)
            finally:
                release.set()
            assert first.result().is_file() and second.result().is_file()
        assert len(created) == 1
        assert created[0][1]["cpu_threads"] == 2
        subtitles.transcribe_to_srt(Path("source.mp4"), tmp_path / "other.srt", model_name="tiny")
        assert len(created) == 2
        assert subtitles._whisper_model.cache_info().currsize == 1
    finally:
        subtitles._whisper_model.cache_clear()


def test_typed_state_keeps_legacy_callers_and_preview_encoder():
    from dataclasses import replace
    from douyinhehe.editor_ops import ClipEditState, preset_from_editor_state, preview_preset

    state = ClipEditState(output_size=(720, 1280), fit_mode="pad", mask_mode="blur")
    updated = replace(state, brightness=0.2)
    assert state.brightness == 0
    preset = preset_from_editor_state(updated)
    assert preset.brightness == 0.2 and preset.encoder_preset == "medium"
    assert preview_preset(preset, source_duration=10).encoder_preset == "veryfast"


def test_windows_sharing_violation_retry_is_bounded(tmp_path, monkeypatch):
    import douyinhehe.file_ops as files

    target = tmp_path / "config.json"
    target.write_text("original")
    real_replace = files.os.replace
    attempts = []
    monkeypatch.setattr(files, "sys", SimpleNamespace(platform="win32"))
    monkeypatch.setattr(files.time, "sleep", lambda delay: None)

    def briefly_locked(source, destination):
        attempts.append(source)
        if len(attempts) < 3:
            error = PermissionError("temporary Windows sharing violation")
            error.winerror = 32
            raise error
        return real_replace(source, destination)

    monkeypatch.setattr(files.os, "replace", briefly_locked)
    atomic_write_text(target, "updated")
    assert target.read_text() == "updated" and len(attempts) == 3

    def permanently_locked(*args):
        error = PermissionError("persistent destination lock")
        error.winerror = 32
        attempts.append(None)
        raise error

    attempts.clear()
    monkeypatch.setattr(files.os, "replace", permanently_locked)
    with pytest.raises(PermissionError):
        atomic_write_text(target, "unpublished")
    assert len(attempts) == 6
    assert target.read_text() == "updated"
    assert not list(tmp_path.glob(".*.tmp"))
