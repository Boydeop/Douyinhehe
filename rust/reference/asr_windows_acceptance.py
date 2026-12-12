"""Windows-only reference acceptance orchestration; never application runtime.

Uses the unchanged authored fixture generator and original-twice comparator.
All model/native/audio artifacts keep their actual hashes and raw output.
"""
import argparse
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys


PINS = {
    'numpy': '2.5.5', 'faster-whisper': '1.2.1', 'ctranslate2': '4.9.1',
    'av': '16.1.0', 'onnxruntime': '1.32.0', 'tokenizers': '0.22.2',
    'huggingface-hub': '0.36.0',
}


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2, default=str), encoding='utf-8')


def run(command, prefix, *, timeout=1800, required=True):
    prefix.parent.mkdir(parents=True, exist_ok=True)
    write_json(prefix.with_suffix('.command.json'), {'argv': list(map(str, command)), 'timeout': timeout})
    # Bytes retain exact subprocess streams, independent of the Windows codepage.
    result = subprocess.run(list(map(str, command)), capture_output=True, timeout=timeout, check=False)
    prefix.with_suffix('.stdout.txt').write_bytes(result.stdout)
    prefix.with_suffix('.stderr.txt').write_bytes(result.stderr)
    print(json.dumps({'command': str(prefix), 'returncode': result.returncode}), flush=True)
    if result.returncode:
        # The checked PowerShell wrapper bounds/encodes this diagnostic again.
        print(result.stdout[-6000:].decode('utf-8', 'replace'), flush=True)
        print(result.stderr[-6000:].decode('utf-8', 'replace'), file=sys.stderr, flush=True)
        if required:
            raise RuntimeError(f'{prefix.name} failed with exit {result.returncode}')
    return result


def json_result(result):
    rows = [json.loads(line) for line in result.stdout.decode('utf-8').splitlines() if line.startswith('{')]
    if len(rows) != 1:
        raise RuntimeError('Expected exactly one native JSON response')
    return rows[0]


def classify_case(report, returncode):
    original = report.get('original', [])
    exact = (returncode == 0 and report.get('status') == 'pass'
        and report.get('original_stable') is True and report.get('exact_match') is True
        and len(original) == 2)
    inferred = (exact and all(row.get('status') == 'ok' for row in original)
        and report.get('native', {}).get('status') == 'ok')
    return exact, inferred


def acceptance_failures(results):
    failures = [f"{row['mode']}/{row['audio']}" for row in results if row.get('exact_parity') is not True]
    expected = {(mode, name) for mode in ('vad', 'asr')
        for name in ('mandarin-short', 'mandarin-pauses', 'mandarin-long', 'silence')}
    if len(results) != 8 or {(row['mode'], row['audio']) for row in results} != expected:
        failures.append('corpus/incomplete-or-duplicate-cases')
    # Exact matching rejection is valid behavior, but cannot prove weighted ASR.
    if not any(row['mode'] == 'asr' and row['audio'] != 'silence'
            and row.get('exact_parity') is True and row.get('successful_inference') is True
            for row in results):
        failures.append('weighted-asr/no-successful-non-silence-inference')
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--evidence', required=True, type=Path)
    parser.add_argument('--model-cache', required=True, type=Path)
    args = parser.parse_args()
    if os.name != 'nt':
        parser.error('This acceptance job requires actual Windows native execution')
    evidence = args.evidence.resolve()
    evidence.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve(strict=True)
    packages = {name: importlib.metadata.version(name) for name in PINS}
    if packages != PINS:
        raise RuntimeError(f'Reference package pins differ: {packages}')
    import faster_whisper
    import onnxruntime
    from huggingface_hub import HfApi
    runtime = (Path(onnxruntime.__file__).parent / 'capi/onnxruntime.dll').resolve(strict=True)
    vad = (Path(faster_whisper.__file__).parent / 'assets/silero_vad_v6.onnx').resolve(strict=True)
    write_json(evidence / 'reference-runtime.json', {
        'packages': packages, 'python': sys.version, 'executable': sys.executable,
        'native_binary': str(binary), 'native_binary_sha256': digest(binary),
        'ort_library': str(runtime), 'ort_sha256': digest(runtime),
        'vad_model': str(vad), 'vad_sha256': digest(vad),
        'rustflags': os.environ.get('RUSTFLAGS'), 'device': 'cpu', 'threads': 2, 'seed': 42,
        'reference_sources': {str(path): digest(path) for path in (Path(__file__),
            Path('rust/reference/asr_audio_fixture.py'), Path('rust/reference/asr_parity.py'))},
        'fixture_tools': {name: {'path': str(Path(shutil.which(name)).resolve(strict=True)),
            'sha256': digest(shutil.which(name))} for name in ('espeak-ng', 'ffmpeg')},
    })
    native_runtime = json_result(run([binary, '--mode', 'runtime'], evidence / 'native-runtime'))
    write_json(evidence / 'native-runtime.json', native_runtime)
    if (native_runtime.get('status') != 'ok' or native_runtime.get('native_ctranslate2') != '4.9.1'
            or native_runtime.get('bridge_abi_version') != 2 or native_runtime.get('weights_loaded') is not False
            or native_runtime.get('native_seed_call_succeeded') is not True
            or native_runtime.get('native_math', {}).get('numpy_version') != '2.5.5'
            or native_runtime.get('native_math', {}).get('status') != 'ok'
            or native_runtime.get('native_math', {}).get('selftest', {}).get('finite') is not True):
        raise RuntimeError('Native engine/math runtime acceptance failed')
    info = HfApi().model_info('Systran/faster-whisper-tiny', files_metadata=True)
    if not re.fullmatch('[0-9a-f]{40}', info.sha):
        raise RuntimeError(f'Invalid official model revision {info.sha}')
    write_json(evidence / 'model-revision.json', {
        'repository': 'Systran/faster-whisper-tiny', 'revision': info.sha,
        'source': 'https://huggingface.co/Systran/faster-whisper-tiny',
        'files': [vars(row) for row in info.siblings],
    })
    download = json_result(run([binary, '--mode', 'download', '--model', 'tiny',
        '--revision', info.sha, '--cache', args.model_cache.resolve()], evidence / 'native-model-download'))
    if download.get('status') != 'ok':
        raise RuntimeError('Native model download failed')
    model = Path(download['model_dir']).resolve(strict=True)
    if model.name != info.sha:
        raise RuntimeError('Native cache resolved a different model revision')
    write_json(evidence / 'model-files.json', {
        file.name: {'bytes': file.stat().st_size, 'sha256': digest(file)}
        for file in sorted(model.iterdir()) if file.is_file()
    })
    run([sys.executable, 'rust/reference/asr_audio_fixture.py', '--output-dir', evidence / 'audio'],
        evidence / 'authored-fixture-generator')
    results = []
    for mode in ('vad', 'asr'):
        for name in ('mandarin-short', 'mandarin-pauses', 'mandarin-long', 'silence'):
            folder = evidence / mode / name
            common = ['--rust-binary', binary, '--model-dir', model, '--audio', evidence / f'audio/{name}.wav',
                '--vad-model', vad, '--runtime', runtime]
            command = [sys.executable, 'rust/reference/asr_parity.py', *common,
                '--threads', '2', '--seed', '42', '--output-dir', folder]
            if mode == 'vad':
                command.append('--vad-only')
            try:
                outcome = run(command, folder / 'comparison', required=False)
                report = json.loads((folder / 'asr-parity.json').read_text(encoding='utf-8'))
                exact, inferred = classify_case(report, outcome.returncode)
                results.append({'mode': mode, 'audio': name, 'returncode': outcome.returncode,
                    'exact_parity': exact, 'successful_inference': inferred,
                    'report': str(folder / 'asr-parity.json')})
                if not exact:
                    if mode == 'asr':
                        run([sys.executable, 'rust/reference/asr_feature_compare.py', *common,
                            '--output-dir', evidence / 'diagnostic' / name,
                            '--original-report', folder / 'asr-parity.json'],
                            evidence / 'diagnostic' / name / 'comparison', required=False)
            except Exception as error:
                results.append({'mode': mode, 'audio': name, 'exact_parity': False,
                    'successful_inference': False, 'error': repr(error)})
    failures = acceptance_failures(results)
    write_json(evidence / 'summary.json', {'platform': 'windows-x86_64', 'device': 'cpu',
        'model': 'official tiny', 'revision': info.sha, 'cases': results, 'failures': failures,
        'scope': 'All authored fixtures compare exact behavior, including stable expected rejections, original twice versus native; at least one non-silence ASR fixture must recognize successfully. No hardware audio, microphone, GPU, live-provider or full-application acceptance.'})
    if failures:
        raise RuntimeError('Exact Windows ASR acceptance failed: ' + ', '.join(failures))
    print('PASS: 4 Windows ASR + 4 real Silero VAD exact behavior comparisons, original twice; successful non-silence weighted inference verified.')


if __name__ == '__main__':
    main()
