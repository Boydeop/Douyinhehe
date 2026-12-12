"""Review-only crash regression; no weights, network or implementation changes."""
import json, subprocess, tempfile
from pathlib import Path
from faster_whisper.feature_extractor import FeatureExtractor
root = Path('/workspace/Douyinhehe')
config = {'feature_size': 18446744073709551615}
try:
    FeatureExtractor(**config)
except Exception as error:
    print(json.dumps({'original_kind': type(error).__name__, 'original_message': str(error)}))
with tempfile.TemporaryDirectory(prefix='native-asr-review-') as folder:
    path = Path(folder)
    (path / 'preprocessor_config.json').write_text(json.dumps(config))
    result = subprocess.run([
        '/workspace/scratch/douyin-asr-target/debug/asr_oracle',
        '--mode', 'features', '--model-dir', str(path),
        '--vad-model', str(root / '.venv/lib/python3.12/site-packages/faster_whisper/assets/silero_vad_v6.onnx'),
        '--runtime', str(root / '.venv/lib/python3.12/site-packages/onnxruntime/capi/libonnxruntime.so.1.32.0'),
        '--audio', '/workspace/scratch/asr-mandarin-fixtures/silence.wav',
        '--output', str(path / 'tensor.bin'),
    ], capture_output=True, text=True, timeout=15)
    print(json.dumps({'native_status': result.returncode, 'native_stdout': result.stdout, 'native_stderr': result.stderr}))
