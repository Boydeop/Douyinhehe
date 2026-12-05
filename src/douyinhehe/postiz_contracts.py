"""DTOs for Postiz's documented POST /posts response (postId/integration)."""
from __future__ import annotations

from typing import TypedDict


class ProviderPost(TypedDict):
    post_id: str
    integration_id: str


class ScheduleResult(TypedDict):
    response: object
    scheduled_at: str
    target_count: int
    provider_ids: list[str]
    provider_posts: list[ProviderPost]
    media: dict


class ReceiptUncertain(RuntimeError):
    """The write was sent; never treat malformed/partial receipts as safe to retry."""

    def __init__(self, message: str, posts: list[ProviderPost]):
        super().__init__(message)
        self.posts = posts


def parse_created_posts(body: object, expected: set[str]) -> list[ProviderPost]:
    posts: list[ProviderPost] = []
    valid = isinstance(body, list) and bool(body)
    if isinstance(body, list):
        for row in body:
            if (not isinstance(row, dict) or not isinstance(row.get("postId"), str)
                    or not row["postId"].strip() or not isinstance(row.get("integration"), str)
                    or not row["integration"].strip()):
                valid = False
                continue
            posts.append({"post_id": row["postId"], "integration_id": row["integration"]})
    actual = [row["integration_id"] for row in posts]
    if (not valid or set(actual) != expected or len(actual) != len(expected)
            or len({row["post_id"] for row in posts}) != len(posts)):
        raise ReceiptUncertain("Postiz đã nhận lượt gửi nhưng receipt thiếu/trùng kênh hoặc sai cấu trúc. "
                               "Cần đối soát trước khi gửi lại.", posts)
    return posts
