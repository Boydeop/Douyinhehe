"""Read-only comparison of the platform's original and native CTA font behavior.

Unlike portable historical DejaVu replay, this checks the original platform font
selection (for example Windows Arial). No source or immutable case is rewritten.
"""
from __future__ import annotations
import argparse
from dataclasses import asdict
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import traceback

DIAGNOSTICS: dict[str, object] = {"stage": "initializing"}
REPORT_PATH: Path | None = None

def stage(name: str) -> None:
    DIAGNOSTICS["stage"] = name
    print(f"Platform CTA stage: {name}", flush=True)

def annotation(message: str) -> None:
    message = message[:1800].replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    print(f"::error title=Native CTA parity::{message}", flush=True)

def tail(value: str | bytes | None) -> str:
    if isinstance(value, bytes):
        value = value.decode("utf-8", errors="replace")
    return (value or "")[-1800:]


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def original(payload: dict) -> dict:
    from douyinhehe.overlay_layout import font, layout_cta
    try:
        if payload['op'] == 'bounds':
            result = font(payload.get('font_size', 40)).getbbox(payload.get('text', ''))
        else:
            result = asdict(layout_cta(payload.get('text', ''), payload.get('width', 1080),
                payload.get('height', 1920), payload.get('font_size', 40),
                payload.get('position', 'bottom')))
        return {'ok': json.loads(json.dumps(result, ensure_ascii=False))}
    except Exception as error:
        return {'error': {'kind': type(error).__name__, 'message': str(error)}}


def first_difference(expected, actual, path='$') -> dict | None:
    if expected == actual:
        return None
    if isinstance(expected, dict) and isinstance(actual, dict):
        for key in sorted(expected.keys() | actual.keys()):
            if key not in expected or key not in actual:
                return {'path': f'{path}.{key}', 'expected_present': key in expected,
                    'actual_present': key in actual}
            difference = first_difference(expected[key], actual[key], f'{path}.{key}')
            if difference is not None:
                return difference
    if isinstance(expected, list) and isinstance(actual, list):
        for index, (left, right) in enumerate(zip(expected, actual)):
            difference = first_difference(left, right, f'{path}[{index}]')
            if difference is not None:
                return difference
        return {'path': path + '.length', 'expected': len(expected), 'actual': len(actual)}
    return {'path': path, 'expected': expected, 'actual': actual}


def platform_font_metadata() -> dict:
    from PIL import features
    from douyinhehe.overlay_layout import font
    selected_font = font(40)
    selected = getattr(selected_font, 'path', None)
    selected = Path(os.fsdecode(selected)) if isinstance(selected, (str, bytes, os.PathLike)) else None
    engine = getattr(selected_font, 'layout_engine', None)
    return {'Pillow': importlib.metadata.version('Pillow'),
        'font': str(selected) if selected else None,
        'font_sha256': digest(selected) if selected and selected.is_file() else None,
        'layout_engine': getattr(engine, 'name', str(engine)),
        'font_libraries': {name: features.version(name) for name in ('freetype2', 'raqm', 'harfbuzz', 'fribidi')}}


def main() -> int:
    global REPORT_PATH
    stage("parsing arguments")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--report', required=True, type=Path)
    args = parser.parse_args()
    REPORT_PATH = args.report
    stage("reading immutable layout inputs")
    root = Path(__file__).resolve().parents[3]
    inputs = [json.loads(line)['input'] for line in
        (root/'rust/reference/media/geometry-layout-cases.jsonl').read_text(encoding='utf-8').splitlines()]
    inputs = [value for value in inputs if value['op'] in ('bounds', 'layout')]
    DIAGNOSTICS['total_inputs'] = len(inputs)
    if not inputs:
        raise RuntimeError('No immutable layout inputs found')
    # DOUYINHEHE_FONT applies only to Rust; retaining it would compare different policies.
    if os.environ.get('DOUYINHEHE_FONT'):
        raise RuntimeError('Unset DOUYINHEHE_FONT for original platform-font acceptance')
    stage("running native layout oracle")
    process = subprocess.run([str(args.binary.resolve())], input=''.join(json.dumps(value)+'\n' for value in inputs),
        text=True, encoding='utf-8', capture_output=True, timeout=240, check=False)
    DIAGNOSTICS.update(native_returncode=process.returncode,
        native_stdout_tail=tail(process.stdout), native_stderr_tail=tail(process.stderr))
    stage("parsing native layout output")
    actual = [json.loads(line) for line in process.stdout.splitlines()]
    if process.returncode or len(actual) != len(inputs):
        raise RuntimeError(f'Native layout oracle failed ({process.returncode}): {process.stderr[-1800:]}')
    stage("capturing platform font metadata")
    font_metadata = platform_font_metadata()
    DIAGNOSTICS['platform_font'] = font_metadata
    stage("comparing unchanged original twice")
    results = []
    for index, (payload, native) in enumerate(zip(inputs, actual)):
        first, second = original(payload), original(payload)
        passed = first == second and first == native
        results.append({'case': index+1, 'input': payload, 'original_stable': first == second,
            'original': first, 'native': native, 'passed': passed})
        if not passed:
            annotation(json.dumps({'case': index + 1, 'input': payload,
                'original_stable': first == second,
                'difference': first_difference(first, native),
                'original_instability': first_difference(first, second),
                'platform_font': font_metadata}, ensure_ascii=False, separators=(',', ':')))
    report = {'platform': platform.platform(), **font_metadata,
        'native_binary_sha256': digest(args.binary), 'passed': sum(value['passed'] for value in results),
        'total': len(results), 'comparison': 'exact; original twice; platform font preference preserved', 'cases': results}
    stage("writing exact comparison report")
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(json.dumps(report, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    print(f'Platform CTA: {report["passed"]}/{report["total"]} exact', flush=True)
    return 0 if report['passed'] == report['total'] else 1


if __name__ == '__main__':
    try:
        raise SystemExit(main())
    except Exception as error:
        if isinstance(error, subprocess.TimeoutExpired):
            DIAGNOSTICS.update(native_stdout_tail=tail(error.stdout), native_stderr_tail=tail(error.stderr))
        failure = {'status': 'framework-error', **DIAGNOSTICS,
            'error_kind': type(error).__name__, 'error_message': str(error)[:1800],
            'traceback': traceback.format_exc(limit=12)[-6000:]}
        annotation(f"{DIAGNOSTICS['stage']}: {type(error).__name__}: {error}")
        if REPORT_PATH is not None:
            try:
                REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)
                REPORT_PATH.write_text(json.dumps(failure, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
            except OSError as report_error:
                annotation(f'Unable to write failure report: {report_error}')
        traceback.print_exc(limit=12, file=sys.stderr)
        raise SystemExit(1) from None
