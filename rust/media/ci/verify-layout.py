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


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--report', required=True, type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[3]
    inputs = [json.loads(line)['input'] for line in
        (root/'rust/reference/media/geometry-layout-cases.jsonl').read_text(encoding='utf-8').splitlines()]
    inputs = [value for value in inputs if value['op'] in ('bounds', 'layout')]
    if not inputs:
        raise RuntimeError('No immutable layout inputs found')
    # DOUYINHEHE_FONT applies only to Rust; retaining it would compare different policies.
    if os.environ.get('DOUYINHEHE_FONT'):
        raise RuntimeError('Unset DOUYINHEHE_FONT for original platform-font acceptance')
    process = subprocess.run([str(args.binary.resolve())], input=''.join(json.dumps(value)+'\n' for value in inputs),
        text=True, encoding='utf-8', capture_output=True, timeout=240, check=False)
    actual = [json.loads(line) for line in process.stdout.splitlines()]
    if process.returncode or len(actual) != len(inputs):
        raise RuntimeError(f'Native layout oracle failed ({process.returncode}): {process.stderr[-1800:]}')
    results = []
    for index, (payload, native) in enumerate(zip(inputs, actual)):
        first, second = original(payload), original(payload)
        passed = first == second and first == native
        results.append({'case': index+1, 'input': payload, 'original_stable': first == second,
            'original': first, 'native': native, 'passed': passed})
        if not passed:
            print(f'::error title=Native CTA parity::Platform font case {index+1} differs; see exact report', flush=True)
    from douyinhehe.overlay_layout import font
    selected = getattr(font(40), 'path', None)
    selected = Path(os.fsdecode(selected)) if isinstance(selected, (str, bytes, os.PathLike)) else None
    report = {'platform': platform.platform(), 'Pillow': importlib.metadata.version('Pillow'),
        'font': str(selected) if selected else None,
        'font_sha256': digest(selected) if selected and selected.is_file() else None,
        'native_binary_sha256': digest(args.binary), 'passed': sum(value['passed'] for value in results),
        'total': len(results), 'comparison': 'exact; original twice; platform font preference preserved', 'cases': results}
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(json.dumps(report, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    print(f'Platform CTA: {report["passed"]}/{report["total"]} exact', flush=True)
    return 0 if report['passed'] == report['total'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
