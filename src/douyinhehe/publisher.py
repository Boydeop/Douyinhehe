"""Postiz publisher: real upload/scheduling using documented public API."""

from __future__ import annotations

from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import urlsplit
from typing import Callable
from collections import OrderedDict
import copy
import hashlib
import threading
import time
from concurrent.futures import FIRST_COMPLETED, CancelledError, ThreadPoolExecutor, wait
from contextvars import copy_context

from .tasks import check_cancelled
from .postiz_contracts import ScheduleResult, ReceiptUncertain, parse_created_posts

import httpx

_SCHEMA_CACHE: OrderedDict[tuple[str, str, str], tuple[float, dict]] = OrderedDict()
_SCHEMA_LOCK = threading.Lock()
SCHEMA_TTL_SECONDS = 300


def clear_schema_cache() -> None:
    with _SCHEMA_LOCK:
        _SCHEMA_CACHE.clear()


def load_channel_schemas(client: PostizClient, *, refresh: bool = False, concurrency: int = 4) -> list[dict]:
    """Bound cold-schema requests; cancellation stops replenishing the in-flight window."""
    if not 1 <= concurrency <= 4:
        raise ValueError("Chỉ tải đồng thời từ 1 đến 4 cấu hình kênh.")
    check_cancelled()
    channels = client.integrations()
    check_cancelled()
    output = list(channels)

    def fetch(channel: dict) -> dict:
        check_cancelled()
        try:
            schema = client.integration_settings(str(channel['id']), refresh=refresh)
            return channel | {'schema': schema}
        except CancelledError:
            raise
        except Exception as exc:
            return channel | {'schema_error': f'Chưa lấy được cấu hình kênh · {type(exc).__name__}'}

    pool = ThreadPoolExecutor(max_workers=concurrency, thread_name_prefix='postiz-schema')
    pending = {}
    following = iter(enumerate(channels))
    def submit_next() -> None:
        check_cancelled()
        entry = next(following, None)
        if entry is not None:
            index, channel = entry
            pending[pool.submit(copy_context().run, fetch, channel)] = index
    try:
        for _ in range(concurrency):
            submit_next()
        while pending:
            check_cancelled()
            completed, _ = wait(pending, timeout=.05, return_when=FIRST_COMPLETED)
            for future in completed:
                output[pending.pop(future)] = future.result()
                submit_next()
        check_cancelled()
        return output
    finally:
        for future in pending:
            future.cancel()
        pool.shutdown(wait=True, cancel_futures=True)


def validate_postiz_url(base_url: str) -> str:
    url = base_url.rstrip("/")
    parsed = urlsplit(url)
    if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password or parsed.query or parsed.fragment:
        raise ValueError("Postiz API URL phải dùng HTTPS và không chứa tài khoản, query hoặc fragment.")
    return url


def schedule_timestamp(value: datetime) -> str:
    if value.tzinfo is None or value.utcoffset() is None:
        raise ValueError("Thời gian lên lịch cần múi giờ xác định.")
    if value <= datetime.now(timezone.utc):
        raise ValueError("Lịch đăng phải trong tương lai.")
    return value.astimezone(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


class PostizClient:
    def __init__(self, api_key: str, base_url: str = "https://api.postiz.com", *, transport=None):
        if not api_key.strip():
            raise ValueError("Cần API key của Postiz.")
        self.base_url = validate_postiz_url(base_url)
        self._account = hashlib.sha256(api_key.strip().encode()).hexdigest()
        self.client = httpx.Client(base_url=self.base_url, timeout=120,
                                   headers={"Authorization": api_key.strip()},
                                   follow_redirects=False, transport=transport)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.client.close()

    def integrations(self) -> list[dict]:
        resp = self.client.get("/public/v1/integrations")
        resp.raise_for_status()
        payload = resp.json()
        if isinstance(payload, list):
            return payload
        if isinstance(payload, dict):
            for key in ("integrations", "data"):
                if isinstance(payload.get(key), list):
                    return payload[key]
        raise ValueError("Postiz trả định dạng danh sách tích hợp không xác định.")

    def integration_settings(self, identifier: str, *, refresh: bool = False) -> dict:
        from urllib.parse import quote
        check_cancelled()
        key = (self.base_url, self._account, identifier)
        with _SCHEMA_LOCK:
            cached = _SCHEMA_CACHE.get(key)
            if not refresh and cached and time.monotonic() - cached[0] < SCHEMA_TTL_SECONDS:
                _SCHEMA_CACHE.move_to_end(key)
                return copy.deepcopy(cached[1])
        response = self.client.get("/public/v1/integration-settings/" + quote(identifier, safe=""))
        response.raise_for_status()
        check_cancelled()
        output = response.json().get("output", {})
        schema = output.get("settings")
        if not isinstance(schema, dict):
            raise ValueError("Postiz chưa trả schema settings hợp lệ cho kênh.")
        with _SCHEMA_LOCK:
            _SCHEMA_CACHE[key] = (time.monotonic(), copy.deepcopy(schema))
            _SCHEMA_CACHE.move_to_end(key)
            while len(_SCHEMA_CACHE) > 128:
                _SCHEMA_CACHE.popitem(last=False)
        return schema

    def posts(self, start: datetime, end: datetime) -> list[dict]:
        response = self.client.get("/public/v1/posts", params={
            "startDate": start.isoformat(), "endDate": end.isoformat()})
        response.raise_for_status()
        payload = response.json()
        rows = payload.get("posts") if isinstance(payload, dict) else payload
        if not isinstance(rows, list):
            raise ValueError("Postiz trả danh sách bài không hợp lệ.")
        return rows

    def upload(self, video_path: Path) -> dict:
        file = Path(video_path)
        if not file.is_file() or file.suffix.lower() not in {".mp4", ".mov"}:
            raise ValueError("Chỉ được tải lên file video MP4/MOV có thật.")
        with file.open("rb") as stream:
            response = self.client.post("/public/v1/upload", files={"file": (file.name, stream, "video/mp4")})
        response.raise_for_status()
        media = response.json()
        if not isinstance(media, dict) or not media.get("id") or not media.get("path"):
            raise ValueError("Postiz không trả về id/path của video đã upload.")
        return {"id": media["id"], "path": media["path"]}

    def schedule(self, video_path: Path, scheduled: datetime, integrations: list[dict],
                 caption: str, *, on_uploaded: Callable[[dict], None] | None = None,
                 verify_asset: Callable[[], None] | None = None) -> ScheduleResult:
        """A single user-approved batch request. Provider-specific settings remain explicit."""
        if not integrations:
            raise ValueError("Phải chọn ít nhất một kênh đích.")
        if not caption.strip():
            raise ValueError("Cần mô tả bài đăng (bao gồm nguồn tác giả).")
        when = schedule_timestamp(scheduled)
        if not Path(video_path).is_file():
            raise FileNotFoundError(video_path)
        posts: list[dict] = []
        seen = set()
        for entry in integrations:
            integration_id = entry.get("id")
            provider = entry.get("provider")
            settings = entry.get("settings")
            if not integration_id or not isinstance(provider, str) or not provider.strip():
                raise ValueError("Thiếu integration id hoặc provider.")
            if not isinstance(settings, dict):
                raise ValueError("Cần cấu hình provider từ Postiz; không tự đoán quyền/API.")
            if integration_id in seen:
                continue
            seen.add(integration_id)
            if settings.get("__type") != provider:
                raise ValueError("settings.__type phải trùng provider.")
            posts.append({"integration": {"id": integration_id},
                          "value": [{"content": caption.strip(), "image": []}],
                          "settings": settings})
        check_cancelled()
        media = self.upload(video_path)
        if on_uploaded:
            on_uploaded(media)
        if verify_asset:
            verify_asset()
        check_cancelled()
        for post in posts:
            post["value"][0]["image"] = [media]
        payload = {"type": "schedule", "date": when, "shortLink": False, "tags": [], "posts": posts}
        response = self.client.post("/public/v1/posts", json=payload, timeout=90)
        response.raise_for_status()
        try:
            body = response.json()
        except ValueError as exc:
            raise ReceiptUncertain("Postiz đã nhận lượt gửi nhưng receipt không phải JSON. Cần đối soát.", []) from exc
        receipt = parse_created_posts(body, seen)
        return {"response": body, "scheduled_at": when, "target_count": len(posts),
                "provider_ids": [row["post_id"] for row in receipt], "provider_posts": receipt, "media": media}
