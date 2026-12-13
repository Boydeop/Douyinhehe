"""Unchanged credentials.py save validation with an in-memory keyring sentinel."""
from pathlib import Path
import hashlib
import importlib.util
import json
import sys
import types

ROOT = Path(__file__).resolve().parents[3]
SOURCE = ROOT / 'src/douyinhehe/credentials.py'


def run(name, value):
    calls = []
    backend = types.ModuleType('keyring')
    backend.set_password = lambda *args: calls.append(args)
    def forbidden(*args, **kwargs):
        raise RuntimeError('Credential access forbidden in this oracle')
    backend.get_password = forbidden
    backend.delete_password = forbidden
    previous = sys.modules.get('keyring')
    sys.modules['keyring'] = backend
    try:
        spec = importlib.util.spec_from_file_location('unchanged_credentials_validation', SOURCE)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        try:
            module.save_secret(name, value)
        except Exception as error:
            outcome = {'status': 'error', 'kind': type(error).__name__, 'message': str(error)}
        else:
            if len(calls) != 1 or calls[0][:2] != ('DouyinhehePro', name):
                raise RuntimeError('Unexpected original backend protocol')
            outcome = {'status': 'ok', 'value': calls[0][2]}
        if outcome['status'] == 'error' and calls:
            raise RuntimeError('Original accessed backend for invalid input')
        return {'outcome': outcome, 'backend_calls': len(calls)}
    finally:
        if previous is None:
            sys.modules.pop('keyring', None)
        else:
            sys.modules['keyring'] = previous


def main():
    whitespace = [chr(n) for n in [9, 10, 11, 12, 13, 28, 29, 30, 31, 32, 133, 160, 5760,
                                   *range(8192, 8203), 8232, 8233, 8239, 8287, 12288]]
    inputs = [('credential-validation-probe', value) for value in ['', *whitespace, ''.join(whitespace)]]
    inputs += [('', ''), ('', 'synthetic-probe-only'), ('', '\u001c\u001f')]
    inputs += [('credential-validation-probe', '\u001c\u001d synthetic-probe-only \u001e\u001f'),
               ('credential-validation-probe', ' \t\nsynthetic-probe-only\u3000'),
               (' whitespace-name ', 'synthetic-probe-only')]
    rows = []
    for name, value in inputs:
        first, second = run(name, value), run(name, value)
        if first != second:
            raise RuntimeError('Original validation unstable')
        rows.append({'name': name, 'value': value, 'original_twice_stable': True, **first})
    report = {'schema': 'douyinhehe/credentials-strip-original@1',
              'original_source': str(SOURCE.relative_to(ROOT)),
              'original_source_sha256': hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
              'oracle_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              'real_credential_access': False, 'cases': rows}
    output = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).with_name('original.json')
    output.write_text(json.dumps(report, indent=2, ensure_ascii=True) + '\n')
    print(json.dumps({'cases': len(rows), 'invalid_before_backend': sum(row['outcome']['status'] == 'error' for row in rows),
                      'synthetic_normalization': sum(row['outcome']['status'] == 'ok' for row in rows)}))


if __name__ == '__main__':
    main()
