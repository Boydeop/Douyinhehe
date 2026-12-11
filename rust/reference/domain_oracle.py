"""Transparent original-code boundary for native domain characterization."""
from __future__ import annotations
import dataclasses
from decimal import Decimal, Overflow
from csv import Error as CsvError
from pathlib import Path
import tempfile

from douyinhehe.affiliate import Metrics
from douyinhehe.affiliate_reports import import_report
from douyinhehe.cta_presets import CTAStyle
from douyinhehe.glossary import validate_glossary
from douyinhehe.postiz_contracts import parse_created_posts, ReceiptUncertain
from douyinhehe.subtitles import parse_srt, trim_srt, Caption
from douyinhehe.subtitle_qc import audit_captions


def _decimal_strings(value):
    if isinstance(value, Decimal):
        return format(value, 'f')
    if isinstance(value, dict):
        return {key: _decimal_strings(item) for key, item in value.items()}
    if isinstance(value, list):
        return [_decimal_strings(item) for item in value]
    return value


def domain(action: str, value: dict | str) -> object:
    if action == 'metrics':
        return Metrics(**value).as_dict()
    if action == 'srt_parse':
        return [dataclasses.asdict(caption) for caption in parse_srt(value)]
    if action == 'trim':
        with tempfile.TemporaryDirectory() as folder:
            source, target = Path(folder) / 'in.srt', Path(folder) / 'out.srt'
            source.write_text(value['text'], encoding='utf-8')
            result = trim_srt(source, target, value['start'], value['end'])
            return {'has_captions': result, 'text': target.read_text(encoding='utf-8')}
    if action == 'qc':
        return [dataclasses.asdict(issue) for issue in audit_captions(
            [Caption(**item) for item in value['captions']],
            max_chars=value['max_chars'], max_cps=value['max_cps'])]
    if action == 'glossary':
        return validate_glossary(value)
    if action == 'report':
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'report.csv'
            path.write_text(value['text'], encoding='utf-8')
            rows = import_report(path, limit=value['limit'])
            return _decimal_strings({'rows': rows, 'views': sum(row['views'] for row in rows),
                'clicks': sum(row['clicks'] for row in rows), 'orders': sum(row['orders'] for row in rows),
                'commission': sum((row['commission'] for row in rows), Decimal('0.00'))})
    if action == 'cta':
        style = CTAStyle(**value)
        style.validate()
        return dataclasses.asdict(style)
    if action == 'postiz':
        try:
            return parse_created_posts(value['body'], set(value['expected']))
        except ReceiptUncertain as error:
            return {'uncertain': str(error), 'posts': error.posts}
    raise ValueError('unknown oracle action')
