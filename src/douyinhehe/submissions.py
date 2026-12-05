"""Durable submission identities and structured publishing receipts."""
from __future__ import annotations

import hashlib
import json
import threading
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import datetime, timedelta
from pathlib import Path

import httpx

from .assets import AssetRef, file_identity
from .core import Store
from .publisher import PostizClient, schedule_timestamp, validate_postiz_url
from .postiz_contracts import ReceiptUncertain
from concurrent.futures import CancelledError
from .logging_support import redact


class ReconciliationRequired(RuntimeError):
    pass


@dataclass(frozen=True)
class PublishRequest:
    asset: AssetRef
    scheduled_at: str
    integrations: list[dict]
    caption: str
    base_url: str

    @classmethod
    def capture(cls, video: Path, scheduled: datetime, integrations: list[dict],
                caption: str, base_url: str, *, expected_identity: tuple[int, ...] | None = None) -> "PublishRequest":
        if expected_identity is not None and file_identity(video) != expected_identity:
            raise ValueError("Video thay đổi sau khi xem lại. Hãy xem lại bản mới trước khi gửi.")
        asset = AssetRef.inspect(video)
        if expected_identity is not None and file_identity(video) != expected_identity:
            raise ValueError("Video thay đổi trong khi chuẩn bị gửi.")
        unique: dict[str, dict] = {}
        for entry in integrations:
            unique.setdefault(str(entry["id"]), json.loads(json.dumps(entry)))
        return cls(asset, schedule_timestamp(scheduled),
                   [unique[key] for key in sorted(unique)], caption.strip(), validate_postiz_url(base_url))

    def to_dict(self) -> dict:
        return {"asset": self.asset.to_dict(), "scheduled_at": self.scheduled_at,
                "integrations": self.integrations, "caption": self.caption, "base_url": self.base_url}

    @property
    def key(self) -> str:
        payload = self.to_dict()
        payload["asset"] = {"sha256": self.asset.sha256}
        return hashlib.sha256(json.dumps(payload, sort_keys=True, ensure_ascii=False).encode()).hexdigest()


@contextmanager
def _submission_lease(store: Store, identifier: str, token: str):
    stopped = threading.Event()
    def heartbeat():
        while not stopped.wait(10):
            try:
                if not store.heartbeat_submission(identifier, token):
                    return
            except Exception:
                continue
    worker = threading.Thread(target=heartbeat, daemon=True)
    worker.start()
    try:
        yield
    finally:
        stopped.set()
        worker.join()


def submit_request(store: Store, client: PostizClient, request: PublishRequest) -> dict:
    submission, created = store.begin_submission(request.key, request.to_dict())
    if not created:
        if submission["status"] == "accepted":
            return json.loads(submission["receipt_json"])
        raise ReconciliationRequired("Lượt gửi trước chưa xác định kết quả. Đối soát trong Postiz trước khi gửi lại.")
    receipt = {"submission_id": submission["id"], "scheduled_at": request.scheduled_at,
               "target_count": len(request.integrations), "provider_ids": [], "provider_posts": [], "media": None}

    def uploaded(media: dict) -> None:
        receipt["media"] = media
        store.update_submission(submission["id"], "sending", receipt, owner_token=submission["owner_token"])

    def verify():
        request.asset.verify()
        if not store.heartbeat_submission(submission["id"], submission["owner_token"]):
            raise ReconciliationRequired("Lượt gửi đã hết quyền sở hữu. Cần đối soát trước khi gửi tiếp.")

    try:
        verify()
        with _submission_lease(store, submission["id"], submission["owner_token"]):
            value = client.schedule(
                request.asset.path, datetime.fromisoformat(request.scheduled_at.replace("Z", "+00:00")),
                request.integrations, request.caption, on_uploaded=uploaded,
                verify_asset=verify,
            )
        receipt.update(provider_ids=value["provider_ids"], provider_posts=value["provider_posts"], status="accepted")
        store.update_submission(submission["id"], "accepted", receipt, owner_token=submission["owner_token"])
        return receipt
    except CancelledError:
        receipt["status"] = "not_sent"
        store.update_submission(submission["id"], "not_sent", receipt, owner_token=submission["owner_token"])
        raise
    except Exception as exc:
        if isinstance(exc, ReceiptUncertain):
            receipt.update(provider_posts=exc.posts, provider_ids=[post["post_id"] for post in exc.posts])
        definitive = isinstance(exc, ValueError) or (
            isinstance(exc, httpx.HTTPStatusError) and 400 <= exc.response.status_code < 500)
        status = "rejected" if definitive else "unknown"
        receipt["status"] = status
        store.update_submission(submission["id"], status, receipt, redact(str(exc))[:1000],
                                owner_token=submission["owner_token"])
        raise


def reconciliation_candidates(client: PostizClient, submission: dict) -> list[dict]:
    request = json.loads(submission["request_json"])
    scheduled = datetime.fromisoformat(request["scheduled_at"].replace("Z", "+00:00"))
    targets = {entry["id"] for entry in request["integrations"]}
    results = []
    for post in client.posts(scheduled - timedelta(days=1), scheduled + timedelta(days=1)):
        integration = post.get("integration") or {}
        date = post.get("publishDate", "")
        if not isinstance(date, str):
            continue
        try:
            same_time = datetime.fromisoformat(date.replace("Z", "+00:00")) == scheduled
        except (ValueError, TypeError):
            same_time = False
        if (post.get("id") and integration.get("id") in targets and same_time
                and post.get("content", "").strip() == request["caption"].strip()):
            results.append({"id": str(post["id"]), "integration_id": integration["id"],
                            "state": str(post.get("state", "")), "scheduled_at": date})
    return results
