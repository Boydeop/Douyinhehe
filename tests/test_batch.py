"""Regression tests for v2 explicit-rights queue, restarts and provenance."""

import csv
import json

import pytest

from douyinhehe.batch import BatchItem, enqueue_manifest, read_manifest, run_queue
from douyinhehe.core import Store


def make_manifest(tmp_path, *, authorized=True):
    clip = tmp_path / "item.mp4"
    clip.write_bytes(b"example movie placeholder")
    manifest = tmp_path / "manifest.csv"
    with manifest.open("w", encoding="utf-8", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=["file", "original_url", "creator", "evidence",
                                                    "commercial", "derivative", "cta", "niche"])
        writer.writeheader()
        writer.writerow({"file": "item.mp4", "original_url": "https://www.douyin.com/video/123",
                         "creator": "Original Creator", "evidence": "licensed-contract-1",
                         "commercial": "true" if authorized else "false", "derivative": "true",
                         "niche": "Nhà bếp", "cta": "Link ở hồ sơ"})
    return manifest


def test_manifest_rights_and_dedup(tmp_path):
    manifest = make_manifest(tmp_path)
    items = read_manifest(manifest)
    assert len(items) == 1
    assert items[0].file == tmp_path / "item.mp4"
    store = Store(tmp_path / "storage.db")
    assert enqueue_manifest(store, manifest) == (1, 0)
    assert enqueue_manifest(store, manifest) == (0, 1)
    assert store.render_counts() == {"pending": 1}
    assert store.claim_next_render()["status"] == "pending"
    assert store.render_counts()["running"] == 1
    assert store.recover_interrupted_renders() == 0
    assert store.render_counts()["running"] == 1


def test_missing_commercial_right_blocks_before_job_created(tmp_path):
    manifest = make_manifest(tmp_path, authorized=False)
    store = Store(tmp_path / "storage.db")
    with pytest.raises(ValueError, match="Dòng 1"):
        enqueue_manifest(store, manifest)
    assert store.render_counts() == {}


def test_queue_failed_then_retry_then_provenance(tmp_path, monkeypatch):
    import douyinhehe.batch as batch

    manifest = make_manifest(tmp_path)
    store = Store(tmp_path / "store.db")
    enqueue_manifest(store, manifest)
    out = tmp_path / "exports"

    def failure(*args, **kwargs):
        raise RuntimeError("synthetic failure")

    monkeypatch.setattr(batch, "render_video", failure)
    assert run_queue(store, out)["failed"] == 1
    assert store.render_counts() == {"failed": 1}
    assert store.retry_failed_renders() == 1

    def fake_render(src, dest, preset, progress=None):
        assert preset.creator == ""
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(b"synthetic rendered video")
        return dest

    monkeypatch.setattr(batch, "render_video", fake_render)
    monkeypatch.setattr(batch, "probe_video", lambda _: {"streams": [
        {"codec_type": "video", "codec_name": "h264", "width": 1080, "height": 1920}]})
    report = run_queue(store, out)
    assert report == {"done": 1, "failed": 0, "pending": 0}
    saved = list(out.glob("*.provenance.json"))
    assert len(saved) == 1
    evidence = json.loads(saved[0].read_text(encoding="utf-8"))
    assert evidence["source_url"] == "https://www.douyin.com/video/123"
    assert len(evidence["source_sha256"]) == 64
    assert "creator" not in evidence and "grant_evidence" not in evidence
    assert store.render_counts() == {"done": 1}


def test_json_manifest_and_path_validation(tmp_path):
    clip = tmp_path / "video.mp4"
    clip.write_bytes(b"x")
    row = {"file": "video.mp4", "original_url": "https://www.douyin.com/video/1",
           "creator": "Uploader", "evidence": "License", "commercial": True, "derivative": True}
    manifest = tmp_path / "manifest.json"
    manifest.write_text(json.dumps([row]), encoding="utf-8")
    assert read_manifest(manifest)[0].file == clip
    row["original_url"] = "http://evil.test/video/1"
    manifest.write_text(json.dumps([row]), encoding="utf-8")
    with pytest.raises(ValueError, match="Dòng 1"):
        read_manifest(manifest)


def test_recovered_batch_never_replaces_existing_video(tmp_path, monkeypatch):
    import douyinhehe.batch as batch

    manifest = make_manifest(tmp_path)
    item = read_manifest(manifest)[0]
    store = Store(tmp_path / "jobs.sqlite")
    enqueue_manifest(store, manifest)
    output_folder = tmp_path / "exports"
    output_folder.mkdir()
    original_output = output_folder / f"item_{batch.job_key(item)[:10]}.mp4"
    original_output.write_bytes(b"original rendered output")

    def fake_render(src, target, preset, progress=None):
        assert not target.exists(), "Retry must not overwrite the prior output."
        target.write_bytes(b"replacement render at new path")
        return target

    monkeypatch.setattr(batch, "render_video", fake_render)
    monkeypatch.setattr(batch, "probe_video", lambda _: {"streams": [
        {"codec_type": "video", "codec_name": "h264", "width": 1080, "height": 1920}]})
    result = run_queue(store, output_folder)
    assert result == {"done": 1, "failed": 0, "pending": 0}
    assert original_output.read_bytes() == b"original rendered output"
    new_video = output_folder / f"item_{batch.job_key(item)[:10]}_edited.mp4"
    assert new_video.read_bytes() == b"replacement render at new path"
    assert new_video.with_suffix(".provenance.json").is_file()


def test_render_lease_fences_expired_workers(tmp_path, monkeypatch):
    from types import SimpleNamespace
    import douyinhehe.core as core

    clock = [1000.0]
    monkeypatch.setattr(core, "time", SimpleNamespace(time=lambda: clock[0]))
    store = Store(tmp_path / "jobs.db")
    enqueue_manifest(store, make_manifest(tmp_path))
    first = store.claim_next_render()
    clock[0] += 100
    assert store.heartbeat_render(first["id"], first["owner_token"])
    clock[0] += 100
    assert store.recover_interrupted_renders() == 0
    clock[0] += 21
    assert store.recover_interrupted_renders() == 1
    second = store.claim_next_render()
    assert second["id"] == first["id"] and second["owner_token"] != first["owner_token"]
    assert not store.heartbeat_render(first["id"], first["owner_token"])
    with pytest.raises(RuntimeError, match="lease"):
        store.finish_render(first["id"], "stale.mp4", "", owner_token=first["owner_token"])
    store.finish_render(second["id"], "valid.mp4", "", owner_token=second["owner_token"])
    assert store.render_counts() == {"done": 1}


def test_recovery_during_active_queue_does_not_start_duplicate_worker(tmp_path, monkeypatch):
    import douyinhehe.batch as batch

    store = Store(tmp_path / "jobs.db")
    enqueue_manifest(store, make_manifest(tmp_path))
    other = Store(store.path)

    def render(source, dest, preset, progress=None):
        assert other.recover_interrupted_renders() == 0
        assert run_queue(other, tmp_path / "other") == {"done": 0, "failed": 0, "pending": 0}
        dest.write_bytes(b"rendered")
        return dest

    monkeypatch.setattr(batch, "render_video", render)
    monkeypatch.setattr(batch, "probe_video", lambda _: {"streams": []})
    assert run_queue(store, tmp_path / "out") == {"done": 1, "failed": 0, "pending": 0}


def test_old_queue_database_migrates_and_recovers(tmp_path):
    import sqlite3

    path = tmp_path / "old.db"
    with sqlite3.connect(path) as conn:
        conn.execute("""CREATE TABLE render_jobs (
            id INTEGER PRIMARY KEY, job_key TEXT UNIQUE, status TEXT, payload TEXT,
            result_path TEXT DEFAULT '', error TEXT DEFAULT '', attempts INTEGER DEFAULT 0,
            created_at TEXT, updated_at TEXT)""")
        conn.execute("INSERT INTO render_jobs(job_key,status,payload) VALUES('old','running','{}')")
    store = Store(path)
    assert store.recover_interrupted_renders() == 1
    claimed = store.claim_next_render()
    assert claimed["owner_token"]
    store.finish_render(claimed["id"], "result.mp4", "", owner_token=claimed["owner_token"])


def test_changed_subtitle_or_source_creates_new_job(tmp_path):
    clip = tmp_path / "source.mp4"
    clip.write_bytes(b"source")
    subtitle = tmp_path / "source.srt"
    subtitle.write_text("first version")
    manifest = tmp_path / "manifest.json"
    manifest.write_text(json.dumps([{
        "file": str(clip), "subtitle": str(subtitle), "original_url": "local://source",
        "commercial": True, "derivative": True}]))
    store = Store(tmp_path / "jobs.db")
    assert enqueue_manifest(store, manifest) == (1, 0)
    job = store.claim_next_render()
    store.finish_render(job["id"], "out.mp4", "", owner_token=job["owner_token"])
    assert enqueue_manifest(store, manifest) == (0, 1)
    subtitle.write_text("other version")
    assert enqueue_manifest(store, manifest) == (1, 0)
    clip.write_bytes(b"updated source")
    assert enqueue_manifest(store, manifest) == (1, 0)
