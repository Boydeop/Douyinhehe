"""Reproduce the second audit's data-integrity and submission failures."""
from concurrent.futures import CancelledError, ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
import json
from pathlib import Path
import sys
import threading
import time

import httpx
import pytest

from douyinhehe.assets import AssetRef, create_asset
from douyinhehe.batch import create_local_manifest, enqueue_manifest, run_queue
from douyinhehe.core import LicenseGrant, Store
from douyinhehe.publisher import PostizClient
from douyinhehe.submissions import PublishRequest, ReconciliationRequired, submit_request, reconciliation_candidates


def test_generated_assets_never_replace_an_existing_voice(tmp_path):
    hint = tmp_path / "voice.wav"
    hint.write_bytes(b"prior file")
    def synthesize(text):
        def create(target):
            target.write_bytes(text)
            return target
        return create
    first = create_asset(hint, synthesize(b"clip A"))
    second = create_asset(hint, synthesize(b"clip B"))
    third = create_asset(first.path, synthesize(b"clip C"), version=2)
    assert first.path != second.path != third.path
    assert first.path.read_bytes() == b"clip A"
    assert second.path.read_bytes() == b"clip B"
    assert hint.read_bytes() == b"prior file"
    assert third.version == 2
    assert AssetRef.from_dict(first.to_dict()) == first


def make_manifest(tmp_path, subtitle=True):
    source = tmp_path / "video.mp4"
    source.write_bytes(b"video version one")
    srt = tmp_path / "caption.srt"
    srt.write_text("1\n00:00:00,000 --> 00:00:01,000\nVERSION A\n", encoding="utf-8")
    manifest = tmp_path / "manifest.json"
    row = {"file": str(source), "original_url": "local://test", "commercial": True, "derivative": True}
    if subtitle:
        row["subtitle"] = str(srt)
    manifest.write_text(json.dumps([row]))
    return source, srt, manifest


@pytest.mark.parametrize("changed", ["subtitle", "video"])
def test_queued_job_rejects_changed_inputs_instead_of_rendering_both_versions(tmp_path, monkeypatch, changed):
    import douyinhehe.batch as batch

    source, subtitle, manifest = make_manifest(tmp_path)
    store = Store(tmp_path / "store.db")
    enqueue_manifest(store, manifest)
    (subtitle if changed == "subtitle" else source).write_bytes(b"version B")
    enqueue_manifest(store, manifest)
    rendered = []
    def render(src, dest, preset, progress):
        rendered.append((src.read_bytes(), preset.subtitle.read_bytes()))
        dest.write_bytes(b"rendered")
        return dest
    monkeypatch.setattr(batch, "render_video", render)
    monkeypatch.setattr(batch, "probe_video", lambda _: {"streams": []})
    result = run_queue(store, tmp_path / "out")
    assert result == {"done": 1, "failed": 1, "pending": 0}
    assert len(rendered) == 1
    jobs = store.render_jobs()
    assert jobs[0]["status"] == "done" and jobs[1]["status"] == "failed"
    assert "thay đổi" in jobs[1]["error"]
    assert "sha256" in json.loads(jobs[0]["payload"])["assets"]["file"]


def test_hash_is_reused_across_manifest_enqueue_and_verification(tmp_path, monkeypatch):
    import douyinhehe.batch as batch
    from douyinhehe import file_ops

    source = tmp_path / "video.mp4"
    source.write_bytes(b"unchanged video")
    manifest = tmp_path / "manifest.json"
    file_ops._HASH_CACHE.clear()
    opened = []
    original_open = Path.open
    def open_file(path, mode="r", *args, **kwargs):
        if path == source and mode == "rb":
            opened.append(path)
        return original_open(path, mode, *args, **kwargs)
    monkeypatch.setattr(Path, "open", open_file)
    create_local_manifest(tmp_path, manifest, rights_confirmed=True)
    store = Store(tmp_path / "jobs.db")
    enqueue_manifest(store, manifest)
    monkeypatch.setattr(batch, "render_video", lambda src, dest, preset, progress: dest.write_bytes(b"render"))
    monkeypatch.setattr(batch, "probe_video", lambda _: {"streams": []})
    assert run_queue(store, tmp_path / "out")["done"] == 1
    assert len(opened) == 1


def test_download_registration_preserves_research_metadata(tmp_path):
    store = Store(tmp_path / "store.db")
    grant = LicenseGrant("https://www.douyin.com/video/123", "", "", True, True)
    store.save_source(grant, "Nhà bếp", 88)
    store.register_download_source(grant, "Gia dụng")
    store.save_source(grant)
    row = store.sources()[0]
    assert row["niche"] == "Nhà bếp" and row["score"] == 88
    store.update_download(grant.original_url, tmp_path / "video.mp4")
    assert len(store.sources(downloaded_only=True, limit=1)) == 1


def request_for(path):
    return PublishRequest.capture(path, datetime.now(timezone.utc) + timedelta(days=2),
        [{"id": "channel", "provider": "youtube", "settings": {"__type": "youtube"}}],
        "Nguồn video được cấp phép", "https://api.postiz.com")


def test_persistent_submission_deduplicates_and_stores_full_receipt(tmp_path):
    video = tmp_path / "video.mp4"
    video.write_bytes(b"video")
    store = Store(tmp_path / "store.db")
    request = request_for(video)
    calls = []
    def handler(req):
        calls.append(req.url.path)
        if req.url.path.endswith("/upload"):
            return httpx.Response(200, json={"id": "media", "path": "https://files.test/media.mp4"})
        return httpx.Response(200, json=[{"postId": "post-one", "integration": "channel"}])
    with PostizClient("synthetic", transport=httpx.MockTransport(handler)) as client:
        first = submit_request(store, client, request)
        second = submit_request(Store(store.path), client, request)
    assert first == second and calls == ["/public/v1/upload", "/public/v1/posts"]
    row = store.submissions()[0]
    receipt = json.loads(row["receipt_json"])
    assert receipt["provider_ids"] == ["post-one"] and receipt["submission_id"] == row["id"]
    assert receipt["media"]["id"] == "media" and row["status"] == "accepted"


def test_timeout_requires_reconciliation_across_restart(tmp_path):
    video = tmp_path / "video.mp4"
    video.write_bytes(b"video")
    store = Store(tmp_path / "store.db")
    request = request_for(video)
    calls = []
    def handler(req):
        calls.append(req.url.path)
        if req.url.path.endswith("/upload"):
            return httpx.Response(200, json={"id": "media", "path": "https://files.test/media.mp4"})
        if req.method == "GET":
            return httpx.Response(200, json={"posts": [{
                "id": "actual-post", "content": request.caption, "publishDate": request.scheduled_at,
                "integration": {"id": "channel"}, "state": "QUEUE"}]})
        raise httpx.ReadTimeout("ambiguous network result", request=req)
    with PostizClient("synthetic", transport=httpx.MockTransport(handler)) as client:
        with pytest.raises(httpx.ReadTimeout):
            submit_request(store, client, request)
        row = Store(store.path).submissions()[0]
        assert row["status"] == "unknown"
        with pytest.raises(ReconciliationRequired):
            submit_request(Store(store.path), client, request)
        assert len(calls) == 2
        candidates = reconciliation_candidates(client, row)
        assert candidates[0]["id"] == "actual-post"


def test_two_workers_claim_only_one_network_submission(tmp_path):
    video = tmp_path / "video.mp4"
    video.write_bytes(b"video")
    store = Store(tmp_path / "store.db")
    request = request_for(video)
    started, release = threading.Event(), threading.Event()
    calls = []
    def handler(req):
        calls.append(req.url.path)
        if req.url.path.endswith("/upload"):
            started.set()
            assert release.wait(3)
            return httpx.Response(200, json={"id": "media", "path": "https://files.test/media.mp4"})
        return httpx.Response(200, json=[{"postId": "post", "integration": "channel"}])
    with PostizClient("synthetic", transport=httpx.MockTransport(handler)) as first_client:
        with ThreadPoolExecutor(max_workers=1) as pool:
            first = pool.submit(submit_request, store, first_client, request)
            assert started.wait(3)
            try:
                with PostizClient("synthetic", transport=httpx.MockTransport(handler)) as second_client:
                    with pytest.raises(ReconciliationRequired):
                        submit_request(Store(store.path), second_client, request)
                with pytest.raises(RuntimeError, match="đang hoạt động"):
                    store.update_submission(store.submissions()[0]["id"], "not_sent", {})
            finally:
                release.set()
            assert first.result()["provider_ids"] == ["post"]
    assert len(calls) == 2


def test_cancellation_reaps_owned_child_process(tmp_path, monkeypatch):
    from douyinhehe.processes import run_process
    import douyinhehe.processes as processes
    from douyinhehe.tasks import TaskRecord, task_context

    task = TaskRecord("long command")
    created = []
    original = processes.subprocess.Popen
    def popen(*args, **kwargs):
        child = original(*args, **kwargs)
        created.append(child)
        return child
    monkeypatch.setattr(processes.subprocess, "Popen", popen)
    timer = threading.Timer(0.2, task.cancel_requested.set)
    timer.start()
    start = time.monotonic()
    try:
        with task_context(task), pytest.raises(CancelledError):
            run_process([sys.executable, "-c", "import time; time.sleep(30)"], timeout=35, text=True)
    finally:
        timer.cancel()
    assert time.monotonic() - start < 8
    assert created and all(child.poll() is not None for child in created)


def test_legacy_job_is_bound_only_when_original_identity_still_matches(tmp_path, monkeypatch):
    import douyinhehe.batch as batch

    source, subtitle, manifest = make_manifest(tmp_path)
    item = batch.read_manifest(manifest)[0]
    store = Store(tmp_path / "store.db")
    legacy_key = batch._job_key(item, version=3)
    store.enqueue_renders([(legacy_key, item.payload())])
    monkeypatch.setattr(batch, "render_video", lambda src, dest, preset, progress: dest.write_bytes(b"render"))
    monkeypatch.setattr(batch, "probe_video", lambda _: {"streams": []})
    assert run_queue(store, tmp_path / "out")["done"] == 1
    assert "assets" in json.loads(store.render_jobs()[0]["payload"])


def test_legacy_changed_job_can_be_reenqueued_as_new_identity(tmp_path, monkeypatch):
    import douyinhehe.batch as batch

    source, subtitle, manifest = make_manifest(tmp_path)
    item = batch.read_manifest(manifest)[0]
    store = Store(tmp_path / "store.db")
    store.enqueue_renders([(batch._job_key(item, version=3), item.payload())])
    subtitle.write_text("changed")
    assert enqueue_manifest(store, manifest) == (1, 0)
    monkeypatch.setattr(batch, "render_video", lambda src, dest, preset, progress: dest.write_bytes(b"render"))
    monkeypatch.setattr(batch, "probe_video", lambda _: {"streams": []})
    assert run_queue(store, tmp_path / "out") == {"done": 1, "failed": 1, "pending": 0}


def test_preview_overlay_is_scaled_from_the_final_design_canvas(tmp_path):
    from PIL import Image, ImageChops
    from douyinhehe.editor_ops import preview_preset
    from douyinhehe.media import EditPreset, make_overlay

    preset = EditPreset(width=720, height=1280, cta="Một lời giới thiệu sản phẩm dài cần xuống dòng",
                        original_url="local://source", cta_font_size=40)
    final = tmp_path / "final.png"
    preview = tmp_path / "preview.png"
    sample = preview_preset(preset, source_duration=5)
    make_overlay(preset, final)
    make_overlay(sample, preview)
    with Image.open(final) as full, Image.open(preview) as small:
        expected = full.resize(small.size, Image.Resampling.LANCZOS)
        assert ImageChops.difference(expected, small).getbbox() is None


def test_source_history_and_claim_queries_use_bounded_indexes(tmp_path):
    store = Store(tmp_path / "store.db")
    with store._connect() as connection:
        queue_details = [row[3] for row in connection.execute(
            "EXPLAIN QUERY PLAN SELECT * FROM render_jobs WHERE status='pending' ORDER BY id LIMIT 1")]
        history_details = [row[3] for row in connection.execute(
            "EXPLAIN QUERY PLAN SELECT * FROM sources WHERE file_path<>'' ORDER BY id DESC LIMIT 13")]
    assert any("render_jobs_status_id" in row for row in queue_details)
    assert any("sources_downloaded_id" in row for row in history_details)


def test_configurable_cpu_budget_is_used_by_encoder(tmp_path, monkeypatch):
    import douyinhehe.resources as resources
    from douyinhehe.media import EditPreset, build_edit_command

    monkeypatch.setattr(resources, "_CONFIGURED_THREADS", None)
    monkeypatch.setenv("DOUYINHEHE_CPU_THREADS", "1")
    command = build_edit_command(tmp_path / "source.mp4", tmp_path / "out.mp4",
                                 tmp_path / "overlay.png", EditPreset())
    assert command[command.index("-threads") + 1] == "1"
    assert command[command.index("-filter_complex_threads") + 1] == "1"
    with pytest.raises(ValueError):
        resources.configure_threads(resources.available_cpus() + 1)


def test_asr_cancellation_leaves_no_partial_subtitle(tmp_path, monkeypatch):
    from types import ModuleType, SimpleNamespace
    from douyinhehe import subtitles
    from douyinhehe.tasks import TaskRecord, task_context

    task = TaskRecord("ASR")
    class Model:
        def __init__(self, *args, **kwargs):
            pass
        def transcribe(self, *args, **kwargs):
            def segments():
                yield SimpleNamespace(start=0, end=1, text="first")
                task.cancel_requested.set()
                yield SimpleNamespace(start=1, end=2, text="cancelled")
            return segments(), None
    module = ModuleType("faster_whisper")
    module.WhisperModel = Model
    monkeypatch.setitem(sys.modules, "faster_whisper", module)
    subtitles._whisper_model.cache_clear()
    target = tmp_path / "result.srt"
    try:
        with task_context(task), pytest.raises(CancelledError):
            subtitles.transcribe_to_srt(tmp_path / "video.mp4", target)
        assert not target.exists()
    finally:
        subtitles._whisper_model.cache_clear()


def test_project_assets_are_validated_on_reopen(tmp_path):
    from douyinhehe.editor_ops import ClipEditState
    from douyinhehe.projects import save_project, load_project, state_to_dict

    source = tmp_path / "video.mp4"
    source.write_bytes(b"video")
    voice = tmp_path / "voice.wav"
    voice.write_bytes(b"original voice")
    asset = AssetRef.inspect(voice)
    state = ClipEditState((720, 1280), "pad", "blur", voice=str(voice), voice_asset=asset)
    project = tmp_path / "project.json"
    save_project(project, {"clips": [{"path": str(source), "state": state_to_dict(state)}]})
    assert load_project(project)["clips"][0][1].voice_asset == asset
    voice.write_bytes(b"changed voice")
    with pytest.raises(ValueError, match="thay đổi"):
        load_project(project)


def test_publish_request_rejects_a_file_changed_after_review(tmp_path):
    from douyinhehe.assets import file_identity

    source = tmp_path / "video.mp4"
    source.write_bytes(b"reviewed")
    identity = file_identity(source)
    source.write_bytes(b"new content")
    with pytest.raises(ValueError, match="thay đổi"):
        PublishRequest.capture(source, datetime.now(timezone.utc) + timedelta(days=1),
            [{"id": "channel", "provider": "youtube", "settings": {"__type": "youtube"}}],
            "Nguồn được cấp phép", "https://api.postiz.com", expected_identity=identity)


def test_retry_selected_render_only_requeues_failed_row(tmp_path):
    store = Store(tmp_path / "state.db")
    store.enqueue_renders([("one", {}), ("two", {})])
    first = store.claim_next_render()
    store.finish_render(first["id"], "", "test failure", owner_token=first["owner_token"])
    second = store.claim_next_render()
    assert not store.retry_render(second["id"])
    assert store.retry_render(first["id"])
    assert not store.retry_render(first["id"])
    assert store.render_counts() == {"pending": 1, "running": 1}
