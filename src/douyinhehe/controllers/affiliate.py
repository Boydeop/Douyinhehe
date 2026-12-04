"""Desktop affiliate workflow coordination."""
from __future__ import annotations

import json
from pathlib import Path

from ..affiliate import Metrics
from ..affiliate_reports import import_report


class AffiliateController:
    def __init__(self, view):
        self.view = view

    def on_affiliate_report(self):
        view = self.view
        source = Path(view.affiliate_report.text())
        view.job("Báo cáo affiliate", lambda report: import_report(source),
                 lambda rows: view.report_summary.setPlainText(json.dumps(rows, ensure_ascii=False, indent=2)))

    def on_product(self):
        view = self.view
        try:
            view.store.save_product(view.product_name.text(), view.product_niche.currentText(),
                                    view.product_link.text(), view.product_campaign.text())
            view.refresh_products()
        except Exception as exc:
            view.alert(exc)

    def refresh_products(self):
        view = self.view
        view.products_view.setPlainText("\n".join(
            f"#{p['id']} [{p['niche']}] {p['name']} | {p['campaign']} | {p['affiliate_url']}"
            for p in view.store.products()) or "Chưa có sản phẩm")

    def on_metrics(self):
        view = self.view
        try:
            metrics = Metrics(*(x.value() for x in view.metric_fields)).as_dict()
            view.log(f"CTR {metrics['ctr_percent']}% | CVR {metrics['conversion_percent']}% | "
                     f"Hoa hồng / 1.000 view: {metrics['revenue_per_1000_views']}")
        except Exception as exc:
            view.alert(exc)


