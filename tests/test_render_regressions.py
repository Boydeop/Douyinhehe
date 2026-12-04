"""Exercise actual exported pixels and metadata for the reported media regressions."""
from dataclasses import replace
import shutil
import subprocess

import pytest

from douyinhehe.media import EditPreset, _subtitle_filter, probe_video, render_video
from douyinhehe.subtitles import trim_srt

pytestmark = pytest.mark.skipif(
    not (shutil.which("ffmpeg") and shutil.which("ffprobe")), reason="FFmpeg required")


def make_source(path, *, sar="1", color="black"):
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", f"color={color}:s=256x256:d=4:r=10",
        "-vf", f"setsar={sar}", "-metadata", "title=https://example.test/?token=PRIVATE",
        "-metadata", "artist=Private Person", "-c:v", "mpeg4", str(path),
    ], check=True, capture_output=True, timeout=30)


def frame(path, seconds=0.5):
    result = subprocess.run([
        "ffmpeg", "-v", "error", "-ss", str(seconds), "-i", str(path), "-frames:v", "1",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-",
    ], check=True, capture_output=True, timeout=30)
    return result.stdout


def test_export_strips_source_metadata(tmp_path):
    source, target = tmp_path / "source.mp4", tmp_path / "out.mp4"
    make_source(source)
    with_audio = tmp_path / "audio-source.mp4"
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-i", str(source), "-f", "lavfi", "-i", "sine=duration=4",
        "-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "aac",
        "-metadata:s:a:0", "handler_name=PRIVATE AUDIO", str(with_audio),
    ], check=True, capture_output=True, timeout=30)
    source = with_audio
    render_video(source, target, EditPreset(width=256, height=256, original_url="local://private"))
    info = probe_video(target)
    tags = str(info["format"].get("tags", {})) + str([s.get("tags", {}) for s in info["streams"]])
    assert "PRIVATE" not in tags and "Private Person" not in tags
    assert info["format"]["tags"]["comment"] == "Source: local"


@pytest.mark.parametrize("fit", ["crop", "pad", "blur"])
def test_anamorphic_export_is_square(tmp_path, fit):
    source, target = tmp_path / "source.mp4", tmp_path / "out.mp4"
    make_source(source, sar="2", color="white")
    render_video(source, target, EditPreset(width=256, height=256, fit=fit, trim_end=0.5))
    stream = next(s for s in probe_video(target)["streams"] if s["codec_type"] == "video")
    assert stream["sample_aspect_ratio"] == "1:1"
    assert stream["display_aspect_ratio"] == "1:1"
    if fit == "pad":
        # Display aspect 2:1 should occupy half the square canvas height.
        pixels = frame(target, 0.1)
        assert pixels[(16 * 256 + 128) * 3] < 20
        assert pixels[(128 * 256 + 128) * 3] > 220
        from PIL import Image
        from douyinhehe.studio_engine import extract_preview_frame
        image = extract_preview_frame(source, tmp_path / "frame.png", seconds=0.1,
                                      fit=fit, width=256, height=256)
        with Image.open(image) as screenshot:
            assert screenshot.getpixel((128, 16))[0] < 20
            assert screenshot.getpixel((128, 128))[0] > 220


def test_trim_rebases_real_burned_subtitles_and_handles_quoted_paths(tmp_path):
    folder = tmp_path / "O'Brien, [clips]"
    folder.mkdir()
    source, target = folder / "source.mp4", folder / "out.mp4"
    make_source(source)
    subtitle = folder / "O'Brien.srt"
    subtitle.write_text("1\n00:00:00,000 --> 00:00:01,000\nEARLY\n\n"
                        "2\n00:00:02,000 --> 00:00:03,000\nLATE\n", encoding="utf-8")
    preset = EditPreset(width=256, height=256, subtitle=subtitle, trim_start=2, trim_end=3)
    render_video(source, target, preset)
    expected_srt = folder / "expected.srt"
    expected_srt.write_text("1\n00:00:00,000 --> 00:00:01,000\nLATE\n", encoding="utf-8")
    expected = folder / "expected.mp4"
    render_video(source, expected, replace(preset, subtitle=expected_srt, trim_start=0, trim_end=1))
    assert frame(target) == frame(expected)
    # Also exercise the filter directly, without the render staging filename.
    subprocess.run(["ffmpeg", "-v", "error", "-i", str(source), "-vf", _subtitle_filter(subtitle),
                    "-frames:v", "1", "-f", "null", "-"], check=True, capture_output=True, timeout=30)


def test_caption_intersections_and_empty_interval(tmp_path):
    source, dest = tmp_path / "in.srt", tmp_path / "out.srt"
    source.write_text("1\n00:00:00,000 --> 00:00:02,500\nOVERLAP\n\n"
                      "2\n00:00:03,000 --> 00:00:05,000\nEND\n", encoding="utf-8")
    assert trim_srt(source, dest, 2, 4)
    assert dest.read_text().strip() == ("1\n00:00:00,000 --> 00:00:00,500\nOVERLAP\n\n"
                                       "2\n00:00:01,000 --> 00:00:02,000\nEND")
    assert not trim_srt(source, dest, 6, None)


def test_subtitle_review_preview_rebases_trim(tmp_path):
    from douyinhehe.subtitle_qc import preview_five_seconds

    source = tmp_path / "source.mp4"
    make_source(source)
    subtitle = tmp_path / "O'Brien.srt"
    subtitle.write_text("1\n00:00:00,000 --> 00:00:01,000\nEARLY\n\n"
                        "2\n00:00:02,000 --> 00:00:03,000\nLATE\n", encoding="utf-8")
    actual = preview_five_seconds(source, subtitle, tmp_path / "actual.mp4", start=2)
    subtitle.write_text("1\n00:00:00,000 --> 00:00:01,000\nLATE\n", encoding="utf-8")
    expected = preview_five_seconds(source, subtitle, tmp_path / "expected.mp4")
    assert frame(actual) == frame(expected)
