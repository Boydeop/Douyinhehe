"""Local deterministic FFmpeg editor with source-credit overlays and validation."""

from __future__ import annotations

import json
import re
import copy
from functools import lru_cache
import os
import shutil
import subprocess
import sys
import tempfile
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Callable
from urllib.parse import urlsplit, urlunsplit
from .studio_engine import MaskRegion, parse_regions, mask_filter_chain
from .resources import RENDER_LOCK, cpu_threads
from .processes import run_process
from .assets import AssetRef
from .tasks import check_cancelled


def find_binary(name: str) -> str:
    filename = name + (".exe" if sys.platform == "win32" else "")
    # PyInstaller onedir EXE lives in dist/DouyinhehePro, whereas its
    # _internal module tree may live elsewhere. The portable bin directory
    # must be beside the executable, not inside the unpacked Python modules.
    roots = [Path(sys.executable).resolve().parent]
    if getattr(sys, "frozen", False) and hasattr(sys, "_MEIPASS"):
        roots.append(Path(sys._MEIPASS))
    for root in roots:
        candidate = root / "bin" / filename
        if candidate.is_file():
            return str(candidate)
    resolved = shutil.which(name)
    if resolved:
        return resolved
    raise FileNotFoundError(f"Thiếu {name}. Cài FFmpeg hoặc dùng bản phát hành đi kèm FFmpeg.")


def probe_video(path: Path, ffprobe: str | None = None) -> dict:
    source = Path(path)
    if not source.is_file():
        raise FileNotFoundError(source)
    stat = source.stat()
    signature = (stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns, stat.st_ino)
    return copy.deepcopy(_cached_probe(str(source.resolve()), ffprobe or find_binary("ffprobe"), signature))


@lru_cache(maxsize=128)
def _cached_probe(source: str, ffprobe: str, signature: tuple[int, ...]) -> dict:
    cmd = [ffprobe, "-v", "error", "-show_format", "-show_streams",
           "-of", "json", source]
    proc = run_process(cmd, text=True, timeout=45)
    if proc.returncode:
        raise RuntimeError((proc.stderr or "ffprobe thất bại")[:1000])
    data = json.loads(proc.stdout)
    if not any(s.get("codec_type") == "video" for s in data.get("streams", [])):
        raise ValueError("Tệp không có luồng hình ảnh.")
    return data


@dataclass(frozen=True)
class EditPreset:
    width: int = 1080
    height: int = 1920
    fit: str = "crop"  # crop, pad, blur
    brightness: float = 0.0
    contrast: float = 1.0
    saturation: float = 1.0
    cta: str = ""
    creator: str = ""
    original_url: str = ""
    subtitle: Path | None = None
    narration: Path | None = None
    cta_position: str = "bottom"
    cta_background: str = "#101827"
    cta_foreground: str = "#FFFFFF"
    cta_font_size: int = 40
    masks: tuple[MaskRegion, ...] = ()
    trim_start: float = 0.0
    trim_end: float | None = None
    encoder_preset: str = "medium"
    overlay_size: tuple[int, int] | None = None
    subtitle_asset: AssetRef | None = None
    narration_asset: AssetRef | None = None

    def validate(self) -> None:
        if (self.width < 256 or self.height < 256 or self.width % 2 or self.height % 2
                or self.width * self.height > 3840 * 2160):
            raise ValueError("Kích thước video phải là số chẵn, từ 256px và không vượt quá 4K UHD.")
        if self.fit not in {"crop", "pad", "blur"}:
            raise ValueError("Kiểu căn khung không hợp lệ.")
        if not -0.5 <= self.brightness <= 0.5 or not 0.5 <= self.contrast <= 2.0:
            raise ValueError("Thông số sáng/tương phản vượt giới hạn.")
        if not 0 <= self.saturation <= 2.0:
            raise ValueError("Độ bão hòa màu vượt giới hạn.")
        if len(self.cta) > 140 or len(self.creator) > 140:
            raise ValueError("CTA/tên tác giả quá dài.")
        if self.overlay_size and (min(self.overlay_size) < 256 or self.overlay_size[0] * self.overlay_size[1] > 3840 * 2160):
            raise ValueError("Canvas overlay không hợp lệ.")
        if self.encoder_preset not in {"medium", "veryfast"}:
            raise ValueError("Encoder preset không hợp lệ.")
        parse_regions(self.masks)
        if not 0 <= self.trim_start <= 36000:
            raise ValueError("Mốc bắt đầu phải trong 0 đến 36000 giây.")
        if self.trim_end is not None and not self.trim_start < self.trim_end <= 36000:
            raise ValueError("Mốc kết thúc cần lớn hơn mốc bắt đầu.")
        for path, asset in ((self.subtitle, self.subtitle_asset), (self.narration, self.narration_asset)):
            if asset and (path is None or path.resolve() != asset.path):
                raise ValueError("Tham chiếu asset không khớp đường dẫn.")
        if self.subtitle and not self.subtitle.is_file():
            raise FileNotFoundError(self.subtitle)
        if self.narration and not self.narration.is_file():
            raise FileNotFoundError(self.narration)
        from .cta_presets import CTAStyle
        CTAStyle(self.cta_position, self.cta_background, self.cta_foreground, self.cta_font_size).validate()


def _font(size: int):
    from PIL import ImageFont

    options = ["C:/Windows/Fonts/arialbd.ttf", "C:/Windows/Fonts/arial.ttf", "C:/Windows/Fonts/msyh.ttc",
               "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "DejaVuSans.ttf"]
    for option in options:
        try:
            return ImageFont.truetype(option, size=size)
        except OSError:
            pass
    return ImageFont.load_default()


def _overlay_image(preset: EditPreset):
    """Transparent overlay with CTA, visible author attribution, and safe text wrapping."""
    from PIL import Image, ImageDraw

    image = Image.new("RGBA", (preset.width, preset.height), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    pad = int(preset.width * 0.05)
    headline = preset.cta.strip()
    if headline:
        max_chars = max(20, preset.width // 28)
        lines = []
        words = headline.split()
        current = ""
        for word in words:
            if current and len(current + " " + word) > max_chars:
                lines.append(current)
                current = word
            else:
                current = (current + " " + word).strip()
        if current:
            lines.append(current)
        lines = lines[:3]
        top = int(preset.height * (.40 if preset.cta_position == "center" else .74))
        step = int(preset.cta_font_size * 1.75)
        bottom = min(preset.height - pad, top + step * len(lines) + 95)
        rgb_bg = tuple(bytes.fromhex(preset.cta_background[1:]))
        rgb_fg = tuple(bytes.fromhex(preset.cta_foreground[1:]))
        draw.rounded_rectangle((pad, top, preset.width - pad, bottom), radius=24, fill=(*rgb_bg, 180))
        for index, line in enumerate(lines):
            draw.text((pad + 20, top + 12 + index * step), line, fill=(*rgb_fg, 255),
                      font=_font(preset.cta_font_size))
    # Never fabricate a Douyin credit on personal/local clips.
    if preset.original_url:
        source = ("Video tự quay" if preset.original_url.startswith("local://")
                  else "Nguồn: Douyin" if "douyin.com" in preset.original_url else "Nguồn: Video")
        draw.rounded_rectangle((pad, pad, preset.width - pad, pad + 64),
                               radius=12, fill=(0, 0, 0, 160))
        draw.text((pad + 12, pad + 9), source, fill=(255, 255, 255, 255), font=_font(29))
    return image


def make_overlay(preset: EditPreset, target: Path) -> None:
    from PIL import Image
    width, height = preset.overlay_size or (preset.width, preset.height)
    image = _overlay_image(replace(preset, width=width, height=height, overlay_size=None))
    if image.size != (preset.width, preset.height):
        image = image.resize((preset.width, preset.height), Image.Resampling.LANCZOS)
    target.parent.mkdir(parents=True, exist_ok=True)
    image.save(target)


def _subtitle_filter(path: Path) -> str:
    """Escape path for ffmpeg filtergraph, including drive colon on Windows."""
    # ffmpeg's filtergraph parser consumes one escape layer; protect ':' and '\\'.
    raw = str(path.resolve()).replace("\\", "/")
    # Escape once for the option parser, then again for the filtergraph parser.
    option = "".join("\\" + char if char in "\\':" else char for char in raw)
    escaped = "".join("\\" + char if char in "\\'[],;" else char for char in option)
    return f"subtitles=filename={escaped}"


def safe_source_metadata(url: str) -> str:
    """Never embed account tokens, signatures or query strings in MP4 metadata."""
    if not url:
        return "local"
    if url.startswith("local://"):
        return "local"
    try:
        parts = urlsplit(url)
        if parts.scheme != "https" or not parts.hostname or parts.username or parts.password:
            return "external video"
        # Deliberately drop query, fragment and port. URLs often include cookies
        # or ephemeral session parameters that must not survive in shared MP4s.
        hostname = parts.hostname.lower().rstrip(".")
        if hostname not in {"douyin.com", "iesdouyin.com"} and not (
                hostname.endswith(".douyin.com") or hostname.endswith(".iesdouyin.com")):
            return "external video"
        return urlunsplit(("https", hostname, parts.path, "", ""))
    except ValueError:
        return "external video"


def build_edit_command(source: Path, output: Path, overlay: Path, preset: EditPreset,
                       ffmpeg: str = "ffmpeg") -> list[str]:
    preset.validate()
    w, h = preset.width, preset.height
    if preset.fit == "crop":
        video = f"[0:v]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}[v0]"
    elif preset.fit == "pad":
        video = f"[0:v]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black[v0]"
    else:
        video = (f"[0:v]split=2[bg][fg];[bg]scale={w}:{h}:force_original_aspect_ratio=increase,"
                 f"crop={w}:{h},boxblur=18:1[blur];[fg]scale={w}:{h}:force_original_aspect_ratio=decrease[front];"
                 "[blur][front]overlay=(W-w)/2:(H-h)/2[v0]")
    # Work in display pixels before fitting anamorphic sources into the canvas.
    video = "[0:v]scale=iw*sar:ih,setsar=1[square];" + video.replace("[0:v]", "[square]")
    look = (f"[v0]eq=brightness={preset.brightness}:contrast={preset.contrast}:"
            f"saturation={preset.saturation}[v1]")
    chain = f"{video};{look}"
    subtitle_node = "v1"
    masks, masked_node = mask_filter_chain("v1", preset.masks, w, h)
    if masks:
        chain += ";" + masks
        subtitle_node = masked_node
    if preset.subtitle:
        chain += f";[{subtitle_node}]{_subtitle_filter(preset.subtitle)}[vs]"
        subtitle_node = "vs"
    chain += f";[{subtitle_node}][1:v]overlay=0:0:format=auto:shortest=1,setsar=1,format=yuv420p[vout]"
    cmd = [ffmpeg, "-hide_banner", "-nostdin", "-y", "-progress", "pipe:1", "-nostats", "-filter_complex_threads", str(cpu_threads())]
    if preset.trim_start:
        cmd += ["-ss", str(preset.trim_start)]
    cmd += ["-i", str(source), "-loop", "1", "-i", str(overlay)]
    if preset.narration:
        cmd += ["-i", str(preset.narration)]
    cmd += ["-filter_complex", chain, "-map", "[vout]"]
    cmd += ["-map", "2:a:0"] if preset.narration else ["-map", "0:a?"]
    if preset.trim_end is not None:
        cmd += ["-t", str(preset.trim_end - preset.trim_start)]
    cmd += ["-c:v", "libx264", "-preset", preset.encoder_preset, "-threads", str(cpu_threads()), "-crf", "22", "-pix_fmt", "yuv420p",
            "-r", "30", "-c:a", "aac", "-b:a", "160k", "-ar", "44100", "-movflags", "+faststart",
            # Pad short audio (narration or source track) so -shortest follows video duration.
             "-af", "apad", "-shortest", "-map_metadata", "-1", "-map_metadata:s", "-1",
            "-map_chapters", "-1", "-metadata", f"comment=Source: {safe_source_metadata(preset.original_url)}",
            str(output)]
    return cmd


def render_video(source: Path, target: Path, preset: EditPreset,
                 progress: Callable[[str], None] | None = None) -> Path:
    preset.validate()
    check_cancelled()
    managed_assets = [asset for asset in (preset.subtitle_asset, preset.narration_asset) if asset]
    for asset in managed_assets:
        asset.verify()
    source = Path(source).resolve()
    target = Path(target).resolve()
    if source == target:
        raise ValueError("Không được ghi đè video nguồn.")
    source_info = probe_video(source)
    target.parent.mkdir(parents=True, exist_ok=True)
    # Atomic output: FFmpeg failures must NEVER destroy an earlier valid render.
    # Temp output stays on the same filesystem so os.replace is atomic.
    with tempfile.TemporaryDirectory(prefix=".douyinhehe-", dir=target.parent) as temp:
        overlay = Path(temp) / "credit.png"
        staged = Path(temp) / "render.mp4"
        if preset.subtitle:
            from .subtitles import trim_srt
            subtitle = Path(temp) / "subtitles.srt"
            has_captions = trim_srt(preset.subtitle, subtitle, preset.trim_start, preset.trim_end)
            preset = replace(preset, subtitle=subtitle if has_captions else None, subtitle_asset=None)
        make_overlay(preset, overlay)
        command = build_edit_command(source, staged, overlay, preset, find_binary("ffmpeg"))
        if progress:
            progress(f"Render: {source.name}")
        last_percent = -1
        progress_tail = ""
        duration = float(source_info.get("format", {}).get("duration") or 0)
        end = min(duration, preset.trim_end) if preset.trim_end is not None else duration
        expected = max(0, end - preset.trim_start)

        def report_output(output: str):
            nonlocal last_percent, progress_tail
            lines = (progress_tail + output).split("\n")
            progress_tail = lines.pop()[-4096:]
            values = re.findall(r"out_time_us=(\d+)", "\n".join(lines))
            if progress and expected > 0 and values:
                percent = min(100, int(int(values[-1]) / 10000 / expected))
                if percent != last_percent:
                    progress(f"{percent}% · render {source.name}")
                    last_percent = percent

        with RENDER_LOCK:
            proc = run_process(command, text=True, timeout=7200, on_output=report_output)
        if proc.returncode:
            raise RuntimeError(f"FFmpeg thất bại: {proc.stderr[-2000:]}")
        probe_video(staged)
        if staged.stat().st_size < 1024:
            raise RuntimeError("FFmpeg tạo file rỗng hoặc không hợp lệ.")
        # Publish atomically without clobbering a concurrently created export.
        # The staging directory is on the destination filesystem, so a hard link
        # is an atomic, no-replace operation on supported local filesystems.
        check_cancelled()
        for asset in managed_assets:
            asset.verify()
        try:
            os.link(staged, target)
        except FileExistsError as exc:
            raise FileExistsError(f"File xuất đã tồn tại: {target.name}") from exc
        except OSError as exc:
            raise OSError(
                "Không thể lưu an toàn vào thư mục đích (cần hỗ trợ hard link "
                "trên cùng ổ đĩa). Hãy chọn thư mục NTFS cục bộ."
            ) from exc
    if progress:
        progress(f"Xuất thành công: {target.name}")
    return target
