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
        view.job("Kiểm tra video", lambda progress: delivery_preflight(path, credit=credit, platform=platform),
                 lambda data: view.delivery_result.setPlainText(json.dumps(data, ensure_ascii=False, indent=2)))
