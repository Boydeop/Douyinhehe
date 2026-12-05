"""Authorized public Douyin download adapter; do not bypass login, captcha or access checks."""

from __future__ import annotations

import os
import re
import subprocess
from .processes import run_process
from .tasks import check_cancelled
import sys
import json
import tempfile
from pathlib import Path
from urllib.parse import urlsplit, parse_qs
from typing import Callable

from .core import LicenseGrant, Store
from .diagnostics import diagnose_failure, downloader_status

_URL = re.compile(r"https?://[^\s<>\"']+", re.IGNORECASE)
_ALLOWED = ("douyin.com", "iesdouyin.com")


def is_channel_url(url: str) -> bool:
    """Channel mode must be explicitly scoped to a Douyin user page."""
    try:
        if parse_douyin_urls(url) != [url]:
            return False
        return bool(re.fullmatch(r"/user/[^/]+/?", urlsplit(url).path))
    except ValueError:
        return False



def parse_douyin_urls(text: str) -> list[str]:
    seen: set[str] = set()
    result: list[str] = []
    for match in _URL.findall(text):
        url = match.rstrip(".,);，。！？!?]")
        parts = urlsplit(url)
        host = (parts.hostname or "").lower().rstrip(".")
        if (parts.scheme != "https" or parts.username or parts.password or parts.port or
            not any(host == allowed or host.endswith("." + allowed) for allowed in _ALLOWED)):
            raise ValueError(f"URL không thuộc Douyin HTTPS: {url}")
        if url not in seen:
            seen.add(url)
            result.append(url)
    if not result:
        raise ValueError("Không tìm thấy URL Douyin HTTPS hợp lệ.")
    return result


def selected_video_from_profile(url: str) -> str | None:
    """Convert the explicit ?vid= selection into a direct video URL."""
    if not is_channel_url(url):
        return None
    matches = parse_qs(urlsplit(url).query).get("vid", [])
    if len(matches) != 1 or not re.fullmatch(r"[0-9]{12,24}", matches[0]):
        return None
    return "https://www.douyin.com/video/" + matches[0]


def classify_douyin_url(url: str) -> str:
    """Profile URL must not silently fall through to yt-dlp's unsupported generic extractor."""
    if parse_douyin_urls(url) != [url]:
        raise ValueError("Chỉ chọn một URL Douyin hợp lệ.")
    return "channel" if is_channel_url(url) else "batch"


def f2_worker_executable() -> Path | None:
    from .core import user_data_dir
    name = "DouyinF2Worker.exe" if sys.platform == "win32" else "DouyinF2Worker"
    for folder in (Path(sys.executable).resolve().parent / "bin", user_data_dir() / "tools"):
        path = folder / name
        if path.is_file():
            return path
    return None


def offline_downloader_health() -> dict[str, dict[str, object]]:
    """Check installed downloader binaries without accessing Douyin or cookies.

    A green result means the local engine starts, NOT that a live video is
    accessible. Do not pass credentials to workers or silently upgrade tools.
    """
    from .logging_support import redact

    report: dict[str, dict[str, object]] = {}
    worker = f2_worker_executable()
    if worker is None:
        report["F2"] = {"ready": False, "detail": "Thiếu F2 worker. Giải nén đầy đủ bản portable."}
    else:
        try:
            result = subprocess.run(
                [str(worker), "--doctor"], capture_output=True, text=True,
                encoding="utf-8", errors="replace", timeout=30, check=False,
            )
            detail = redact(((result.stdout or "") + "\n" + (result.stderr or "")).strip())[:400]
            report["F2"] = {
                "ready": result.returncode == 0,
                "detail": detail if result.returncode == 0 else (
                    "F2 worker không chạy được: " + (detail or str(result.returncode))),
            }
        except (OSError, subprocess.TimeoutExpired) as exc:
            report["F2"] = {"ready": False, "detail": f"F2 worker lỗi: {type(exc).__name__}"}
    ytdlp = downloader_status()
    report["yt-dlp"] = {
        "ready": bool(ytdlp.ready),
        "detail": redact(f"{ytdlp.origin}: {ytdlp.version} · {ytdlp.diagnostic}")[:400],
    }
    return report


def _verify_downloaded_media(files: list[Path], folder: Path) -> list[Path]:
    """Accept only real playable video files inside the selected download directory.

    Exit code 0 or an .mp4 filename is not proof of a successful download.
    The check also rejects arbitrary paths emitted by a malformed third-party worker.
    """
    from .media import probe_video

    root = Path(folder).resolve()
    result: list[Path] = []
    seen: set[Path] = set()
    for candidate in files:
        try:
            path = Path(candidate).resolve()
            if (not path.is_relative_to(root) or path.suffix.lower() not in
                    {".mp4", ".mov", ".mkv", ".webm"} or
                    path.stat().st_size < 1024):
                continue
            probe_video(path)
        except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired):
            continue
        if path not in seen:
            seen.add(path)
            result.append(path)
    return result


def _download_f2(url: str, folder: Path, max_items: int,
                 progress: Callable[[str], None] | None, *, mode: str) -> list[Path]:
    """Run the isolated F2 worker in one/post mode and verify actual media output."""
    if mode not in {"one", "post"}:
        raise ValueError("Chế độ F2 phải là video (one) hoặc kênh (post).")
    worker = f2_worker_executable()
    if worker is None:
        raise RuntimeError(
            "Chưa tìm thấy DouyinF2Worker.exe trong thư mục bin. "
            "Hãy dùng bản portable chính thức và giải nén đầy đủ."
        )
    root = folder.resolve()
    root.mkdir(parents=True, exist_ok=True)

    # A fresh owned directory makes the worker's result list unambiguous and
    # bounds filesystem discovery by this download, independent of old history.
    session = Path(tempfile.mkdtemp(prefix="F2-", dir=root))
    result_file = session / ".douyin-f2-result.json"
    command = [str(worker), "--mode", mode, "--url", url,
               "--path", str(session), "--result-file", str(result_file),
               "--max-counts", str(max_items if mode == "post" else 1)]
    if progress:
        progress("F2: đang xử lý " + ("bài đăng kênh" if mode == "post" else "video đơn lẻ/link ngắn"))
    try:
        proc = run_process(command, cwd=str(root), text=True,
                              encoding="utf-8", errors="replace", timeout=3600, check=False,
                              env={**os.environ, "PYTHONIOENCODING": "utf-8"})
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError("F2 hết thời gian chờ sau 60 phút, không tự thử lại vô hạn.") from exc
    except OSError as exc:
        raise RuntimeError(f"Không chạy được F2 worker: {type(exc).__name__}") from exc
    from .logging_support import redact
    diagnostic = redact(((proc.stderr or "") + "\n" + (proc.stdout or ""))[-1600:]).strip()
    if proc.returncode:
        detail = diagnose_failure(diagnostic)
        raise RuntimeError(f"F2 ({mode}) lỗi mã {proc.returncode}. {detail}. "
                           f"Thông tin kỹ thuật: {diagnostic[:650] or 'không có'}")
    try:
        check_cancelled()
        if not result_file.is_file() or result_file.stat().st_size > 2_000_000:
            raise ValueError("Worker chưa trả manifest kết quả hợp lệ; cần dùng worker cùng bản phát hành.")
        payload = json.loads(result_file.read_text(encoding="utf-8"))
        values = payload.get("files") if isinstance(payload, dict) and payload.get("version") == 1 else None
        if not isinstance(values, list) or len(values) > 5000 or not all(isinstance(value, str) for value in values):
            raise ValueError("Manifest kết quả F2 không hợp lệ.")
        candidates = []
        for value in values:
            check_cancelled()
            path = Path(value)
            if path.is_absolute() or not (session / path).resolve().is_relative_to(session.resolve()):
                raise ValueError("F2 trả đường dẫn ngoài lượt tải hiện tại.")
            candidates.append(session / path)
        files = _verify_downloaded_media(candidates, session)
    except (ValueError, OSError, TypeError) as exc:
        raise RuntimeError(f"F2 ({mode}) không ghi video MP4 mới đã xác minh. {exc}") from exc
    finally:
        result_file.unlink(missing_ok=True)
    if not files:
        raise RuntimeError(
            f"F2 ({mode}) kết thúc nhưng không ghi video MP4 mới. "
            "Có thể video đã tải trước, trang không có video công khai, "
            "hoặc Douyin yêu cầu quyền truy cập. "
            f"Chi tiết F2: {diagnostic[:650] or 'không có thông báo'}"
        )
    if progress:
        progress(f"F2 ({mode}): đã xác minh {len(files)} video MP4 mới.")
    return files


def _download_channel_f2(url: str, folder: Path, max_items: int,
                         progress: Callable[[str], None] | None) -> list[Path]:
    """Retained compatibility entry point for channel downloads."""
    return _download_f2(url, folder, max_items, progress, mode="post")


def _download_video_f2(url: str, folder: Path,
                       progress: Callable[[str], None] | None) -> list[Path]:
    """The 3.2 defect: videos and v.douyin.com links were never sent to F2."""
    return _download_f2(url, folder, 1, progress, mode="one")

def download_authorized(url: str, folder: Path, grant: LicenseGrant, store: Store,
                        max_items: int = 30, progress: Callable[[str], None] | None = None,
                        *, mode: str = "auto") -> list[Path]:
    """Download only with a recorded grant; F2 is primary, yt-dlp is conditional fallback.

    Douyin frequently changes access controls. Report failures; no captcha or anti-bot bypass.
    """
    if url not in parse_douyin_urls(url):
        raise ValueError("URL không hợp lệ.")
    grant.validate()
    if grant.original_url != url:
        raise ValueError("Giấy phép phải gắn với đúng URL tải xuống.")
    if mode not in {"auto", "batch", "channel"}:
        raise ValueError("Chế độ tải không hợp lệ.")
    if mode == "auto":
        mode = classify_douyin_url(url)
    if mode == "batch" and is_channel_url(url):
        raise ValueError("Đây là URL hồ sơ Douyin. Chọn Tự nhận diện hoặc Nguyên kênh để dùng F2.")
    if mode == "channel" and not is_channel_url(url):
        raise ValueError("Nguyên kênh yêu cầu URL có dạng douyin.com/user/...")
    if not 0 <= max_items <= 5000 or (mode == "batch" and max_items == 0):
        raise ValueError("Giới hạn tải phải từ 1 đến 5000, hoặc 0 cho toàn kênh.")
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    check_cancelled()
    store.save_source(grant)
    if mode == "channel":
        result = _download_channel_f2(url, folder, max_items, progress)
        for file in result:
            store.update_download(url, file)
        return result

    # Primary route for Douyin videos (including v.douyin.com share links).
    # yt-dlp is a fallback only when F2 is missing or reports unsupported input.
    if f2_worker_executable() is not None:
        try:
            files = _download_video_f2(url, folder, progress)
            for file in files:
                store.update_download(url, file)
            return files
        except RuntimeError as exc:
            error = str(exc).lower()
            access_denied = any(x in error for x in ("403", "429", "captcha", "login",
                                                      "đăng nhập", "xác minh", "forbidden"))
            unsupported = any(x in error for x in ("unsupported", "not supported",
                                                    "không hỗ trợ", "invalid url"))
            if access_denied or not unsupported:
                raise
            if progress:
                progress("F2 không hỗ trợ URL này; đang thử yt-dlp như một phương án dự phòng.")
    elif progress:
        progress("F2 chưa được cài kèm. Đang dùng yt-dlp dự phòng.")

    downloader = downloader_status()
    if not downloader.ready:
        raise RuntimeError("F2 không khả dụng và " + downloader.diagnostic)
    outputs: list[Path] = []

    last_percent = -1
    def hook(info: dict) -> None:
        nonlocal last_percent
        check_cancelled()
        total = info.get("total_bytes") or info.get("total_bytes_estimate")
        if progress and total:
            percent = min(100, int(info.get("downloaded_bytes", 0) * 100 / total))
            if percent != last_percent:
                progress(f"{percent}% · tải video")
                last_percent = percent
        if info.get("status") == "finished":
            file = Path(info.get("filename", ""))
            if file.is_file() and file not in outputs:
                outputs.append(file)
            if progress:
                progress(f"Đã tải: {file.name}")

    options = {
        "outtmpl": str(folder / "%(id)s.%(ext)s"),
        "download_archive": str(folder / ".douyinhehe-downloaded.txt"),
        "playlistend": max_items if max_items else None,
        "noplaylist": mode != "channel",
        "ignoreerrors": False,
        "retries": 2,
        "fragment_retries": 2,
        "noprogress": True,
        "quiet": True,
        "no_warnings": True,
        "progress_hooks": [hook],
    }
    if progress:
        progress(f"Bắt đầu tải {url} (tối đa {max_items} video)")
    try:
        if downloader.executable:
            args = [downloader.executable, "--ignore-config", "--no-progress", "--no-warnings",
                    "--no-overwrites", "--retries", "2", "--fragment-retries", "2",
                    "--download-archive", str(folder / ".douyinhehe-downloaded.txt"),
                    "--yes-playlist" if mode == "channel" else "--no-playlist",
                    "--paths", str(folder), "--output", "%(id)s.%(ext)s",
                    "--print", "after_move:filepath"]
            if max_items:
                args += ["--playlist-end", str(max_items)]
            args.append(url)
            process_result = run_process(args, text=True, timeout=3600)
            if process_result.returncode:
                raise RuntimeError(process_result.stderr[-1500:] or process_result.stdout[-1500:])
            outputs = [Path(x.strip()) for x in process_result.stdout.splitlines()
                       if Path(x.strip()).is_file() and Path(x.strip()) not in outputs]
        else:
            import yt_dlp
            with yt_dlp.YoutubeDL(options) as ydl:
                ydl.download([url])
    except Exception as exc:
        check_cancelled()
        from .logging_support import redact
        detail = redact(str(exc))[-700:]
        raise RuntimeError(f"yt-dlp: {diagnose_failure(detail)}. "
                           f"Chi tiết: {detail}") from exc
    outputs = _verify_downloaded_media(outputs, folder)
    if not outputs:
        raise RuntimeError(
            "yt-dlp kết thúc nhưng không tạo video mới hoặc tệp video hợp lệ. Nguồn có thể đã tải trước "
            "(download archive), đã hết hạn hoặc bị Douyin từ chối. "
            "Không đánh dấu tác vụ là tải thành công."
        )
    for file in outputs:
        store.update_download(url, file)
    return outputs
