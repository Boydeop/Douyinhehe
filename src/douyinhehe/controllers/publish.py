"""Desktop publish workflow coordination."""
from __future__ import annotations

import json
from pathlib import Path

from ..credentials import get_secret
from ..publisher import PostizClient


class PublishController:
    def __init__(self, view):
        self.view = view

    def _postiz_credentials(self):
        view = self.view
        secret = get_secret("postiz")
        if not secret:
            raise ValueError("Chưa lưu Postiz API key ở Cài đặt.")
        return secret, view.postiz_base.text().strip()

    def on_channels(self):
        view = self.view
        try:
            secret, base = view._postiz_credentials()
        except Exception as exc:
            return view.alert(exc)

        def task(report):
            with PostizClient(secret, base) as client:
                return client.integrations()
        def done(integrations):
            view.log(f"Đã tìm thấy {len(integrations)} kênh. Cần điều chỉnh provider settings trước khi lên lịch.")
            selected = []
            for item in integrations:
                provider = item.get("identifier") or item.get("provider") or item.get("type") or ""
                selected.append({"id": item.get("id"), "provider": provider,
                                 "settings": {"__type": provider}})
            view.postiz_integrations.setPlainText(json.dumps(selected, ensure_ascii=False, indent=2))
        view.job("Tải các kênh Postiz", task, done)

    def on_schedule(self):
        view = self.view
        try:
            if not view.postiz_review.isChecked():
                raise PermissionError("Cần đánh dấu duyệt quyền và kiểm tra trước khi đăng.")
            secret, base = view._postiz_credentials()
            video = Path(view.postiz_file.text())
            caption = view.postiz_caption.toPlainText().strip()
            configs = json.loads(view.postiz_integrations.toPlainText())
            if not isinstance(configs, list):
                raise ValueError("Danh sách kênh phải là JSON array.")
            scheduled = view.postiz_date.dateTime().toPython().astimezone()
            if not video.is_file():
                raise FileNotFoundError(video)
            if "nguồn" not in caption.lower() and "source" not in caption.lower():
                raise ValueError("Mô tả phải ghi nguồn rõ ràng trước khi xuất bản.")
        except Exception as exc:
            return view.alert(exc)

        def task(report):
            with PostizClient(secret, base) as client:
                return client.schedule(video, scheduled, configs, caption)
        def done(value):
            view.log(f"Đã gửi yêu cầu lịch đăng {value['scheduled_at']} tới {value['target_count']} kênh. "
                     "Kiểm tra phản hồi Postiz và trạng thái bài trước khi xem là đã xuất bản.")
            view.log("Postiz response: " + str(value["response"])[:900])
            view.store.record_publication(None, "postiz", value["scheduled_at"],
                                          str(value["response"])[:300], "accepted_by_api")
        view.job("Đặt lịch đăng qua Postiz", task, done)


