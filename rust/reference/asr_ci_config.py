"""Shared inputs for the migration-only ASR comparisons."""

MODEL = "Systran/faster-whisper-tiny"
# Published snapshot also recorded in Subtitle Edit's CTranslate2 model catalog.
REVISION = "d90ca5fe260221311c53c58e660288d3deb8d356"
AUDIO_NAMES = ("mandarin-short", "mandarin-pauses", "mandarin-long", "silence")
THREADS = 2
SEED = 42
CASE_TIMEOUT = 300
DIAGNOSTIC_TIMEOUT = 120


def pinned_model_info(api):
    info = api.model_info(MODEL, revision=REVISION, files_metadata=True)
    if info.sha != REVISION:
        raise RuntimeError(f"Expected model revision {REVISION}, got {info.sha}")
    return info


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
        for name in AUDIO_NAMES}
    if len(results) != len(expected) or {(row['mode'], row['audio']) for row in results} != expected:
        failures.append('corpus/incomplete-or-duplicate-cases')
    # Exact matching rejection is valid behavior, but cannot prove weighted ASR.
    if not any(row['mode'] == 'asr' and row['audio'] != 'silence'
            and row.get('exact_parity') is True and row.get('successful_inference') is True
            for row in results):
        failures.append('weighted-asr/no-successful-non-silence-inference')
    return failures
