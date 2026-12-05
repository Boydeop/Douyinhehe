"""Desktop affiliate workflow coordination."""
from __future__ import annotations

from ..view_contracts import DesktopView

from pathlib import Path

from ..affiliate import Metrics
from ..affiliate_reports import prepare_report, ReportSummary


class AffiliateController:
    def __init__(self, view: DesktopView):
        self.view = view

    def on_affiliate_report(self):
        view = self.view
        source = Path(view.affiliate_report.text())
        def done(report: ReportSummary):
            view.report_table.set_records(report.rows)
            view.report_summary.setText(
                f"{len(report.rows)} nhóm · {report.views:,} lượt xem · {report.clicks:,} click · "
                f"{report.orders:,} đơn · {report.commission:,.2f} hoa hồng")
        view.job("Báo cáo affiliate", lambda report: prepare_report(source), done)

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
            values = [widget.value() for widget in view.metric_fields]
            metrics = Metrics(int(values[0]), int(values[1]), int(values[2]), float(values[3])).as_dict()
            view.log(f"CTR {metrics['ctr_percent']}% | CVR {metrics['conversion_percent']}% | "
                     f"Hoa hồng / 1.000 view: {metrics['revenue_per_1000_views']}")
        except Exception as exc:
            view.alert(exc)
