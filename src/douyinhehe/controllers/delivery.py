"""Desktop delivery workflow coordination."""
from __future__ import annotations

from ..view_contracts import DesktopView

import json
from pathlib import Path

from ..delivery import delivery_preflight


class DeliveryController:
    def __init__(self, view: DesktopView):
        self.view = view

    def on_delivery_check(self):
        view = self.view
        path = Path(view.delivery_file.text())
        credit = view.delivery_credit.toPlainText()
        platform = view.delivery_platform.currentData()
        def done(data):
            geometry = data['geometry']
            lines = [f"{data['label']} · Codec: {data['video_codec']} · {data['duration_seconds']:.1f} giây",
                     f"Kích thước lưu trữ: {geometry['storage_width']} × {geometry['storage_height']}",
                     f"SAR: {geometry['sample_aspect_ratio']} · Xoay ngược chiều kim đồng hồ: {geometry['rotation_ccw_degrees']:g}°",
                     f"Kích thước hiển thị: {geometry['display_width']:g} × {geometry['display_height']:g}",
                     f"Tỷ lệ hiển thị: {geometry['display_aspect_ratio']}", '']
            lines.extend(data['warnings'] or ['Không có cảnh báo kỹ thuật trong phạm vi kiểm tra.'])
            lines.extend(['', 'Gợi ý CTA: ' + data['cta_hint'], data['note']])
            view.delivery_result.setPlainText('\n'.join(lines))
        view.job("Kiểm tra video", lambda progress: delivery_preflight(path, credit=credit, platform=platform),
                 done)
