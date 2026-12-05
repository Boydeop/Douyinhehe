"""Desktop affiliate workflow coordination."""
from __future__ import annotations

from ..view_contracts import DesktopView

from pathlib import Path
from datetime import datetime

from ..affiliate import Metrics
from ..affiliate_reports import prepare_report, ReportSummary
from ..async_tables import SQLPageLoader
from ..requests import LatestRequest
from ..tasks import ErrorHandling, check_cancelled


class AffiliateController:
    def __init__(self, view: DesktopView):
        self.view = view
        self._products: SQLPageLoader | None = None
        self._report = LatestRequest()

    def report_path_changed(self):
        self._report.begin(self.view.jobs.cancel)
        name = Path(self.view.affiliate_report.text()).name
        self.view.report_status.setText(f"Đã chọn {name}; chưa tổng hợp." if name else "Chưa chọn CSV.")

    def on_affiliate_report(self):
        view = self.view
        source = Path(view.affiliate_report.text()).expanduser().resolve()
        token = self._report.begin(view.jobs.cancel)
        view.report_status.setText(f"Đang xử lý: {source.name}…")

        def task(_progress) -> ReportSummary:
            try:
                result = prepare_report(source)
            except Exception:
                check_cancelled()
                raise
            check_cancelled()
            return result

        def done(report: ReportSummary):
            if not self._report.current(token):
                return
            view.report_table.set_records(report.rows)
            view.report_summary.setText(
                f"{len(report.rows)} nhóm · {report.views:,} lượt xem · {report.clicks:,} click · "
                f"{report.orders:,} đơn · {report.commission:,.2f} hoa hồng")
            view.report_source.setText(f"Đang xem: {source.name} · tải lúc {datetime.now().astimezone():%Y-%m-%d %H:%M:%S}")
            view.report_source.setToolTip(str(source))
            view.report_status.setText("Đã tổng hợp xong.")

        def error(message: str) -> ErrorHandling:
            if self._report.current(token):
                view.report_status.setText(f"Không tải được {source.name}; dữ liệu đang xem được giữ.")
                view.alert(message)
            return ErrorHandling.HANDLED

        def cancelled():
            if self._report.current(token):
                view.report_status.setText(f"Đã hủy xử lý {source.name}.")

        record = view.job("Báo cáo affiliate", task, done, error, on_cancel=cancelled)
        self._report.attach(token, record)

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
        if self._products is None:
            self._products = SQLPageLoader(view, view.products_view, "Đọc danh sách sản phẩm")
        self._products.refresh(lambda offset: view.store.products(51, offset=offset))

    def on_metrics(self):
        view = self.view
        try:
            values = [widget.value() for widget in view.metric_fields]
            metrics = Metrics(int(values[0]), int(values[1]), int(values[2]), float(values[3])).as_dict()
            view.log(f"CTR {metrics['ctr_percent']}% | CVR {metrics['conversion_percent']}% | "
                     f"Hoa hồng / 1.000 view: {metrics['revenue_per_1000_views']}")
        except Exception as exc:
            view.alert(exc)
