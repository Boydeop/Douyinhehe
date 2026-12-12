"""Orchestration fixtures only; no original app/corpus expectation is changed."""
import unittest
import json
from pathlib import Path
import tempfile
import wave

from asr_windows_acceptance import acceptance_failures, classify_case, digest, verify_corpus


def report(status):
    outcome = ({'status': 'ok', 'bytes': '31'} if status == 'ok' else
        {'status': 'error', 'kind': 'ValueError', 'message': 'fixture expected rejection', 'target_exists': False})
    return {'status': 'pass', 'original_stable': True, 'exact_match': True,
        'original': [dict(outcome), dict(outcome)], 'native': dict(outcome)}


def corpus():
    return [{'mode': mode, 'audio': name, 'exact_parity': True, 'successful_inference': mode == 'vad'}
        for mode in ('vad', 'asr')
        for name in ('mandarin-short', 'mandarin-pauses', 'mandarin-long', 'silence')]


class AcceptanceFixtures(unittest.TestCase):
    def test_exact_value_error_is_individual_parity_without_inference(self):
        self.assertEqual(classify_case(report('error'), 0), (True, False))
        self.assertEqual(classify_case(report('ok'), 0), (True, True))
        bad = report('error') | {'exact_match': False, 'status': 'fail'}
        self.assertEqual(classify_case(bad, 1), (False, False))

    def test_all_error_asr_corpus_cannot_prove_weighted_inference(self):
        self.assertEqual(acceptance_failures(corpus()), ['weighted-asr/no-successful-non-silence-inference'])

    def test_one_success_with_other_exact_rejections_accepts_corpus(self):
        rows = corpus()
        next(row for row in rows if row['mode'] == 'asr' and row['audio'] == 'mandarin-long')['successful_inference'] = True
        self.assertEqual(acceptance_failures(rows), [])
        rows[-1]['exact_parity'] = False
        self.assertEqual(acceptance_failures(rows), ['asr/silence'])

    def test_silence_success_and_missing_cases_do_not_prove_corpus(self):
        rows = corpus()
        rows[-1]['successful_inference'] = True
        self.assertIn('weighted-asr/no-successful-non-silence-inference', acceptance_failures(rows))
        self.assertIn('corpus/incomplete-or-duplicate-cases', acceptance_failures(rows[:-1]))


class CorpusTransferFixtures(unittest.TestCase):
    def make_corpus(self, root):
        files = {}
        for name in ('mandarin-short', 'mandarin-pauses', 'mandarin-long', 'silence'):
            path = root / f'{name}.wav'
            with wave.open(str(path), 'wb') as writer:
                writer.setnchannels(1)
                writer.setsampwidth(2)
                writer.setframerate(16000)
                writer.writeframes(b'\x00\x00' * 160)
            files[path.name] = {'sha256': digest(path), 'seconds': 0.01}
        (root / 'manifest.json').write_text(json.dumps({'files': files,
            'sample_rate': 16000, 'channels': 1, 'sample_format': 's16le'}), encoding='utf-8')
        return self.bind(root)

    def bind(self, root):
        data = {'schema': 'douyinhehe/asr-authored-audio@1',
            'generator_sha256': digest('rust/reference/asr_audio_fixture.py'),
            'files': {path.name: {'bytes': path.stat().st_size, 'sha256': digest(path)}
                for path in root.iterdir() if path.name != 'provenance.json'}}
        path = root / 'provenance.json'
        path.write_text(json.dumps(data), encoding='utf-8')
        return digest(path)

    def test_transferred_bytes_verified_then_tamper_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            sha = self.make_corpus(root)
            self.assertEqual(len(verify_corpus(root, sha)['files']), 4)
            with self.assertRaisesRegex(RuntimeError, 'provenance digest'):
                verify_corpus(root, '0' * 64)
            with (root / 'silence.wav').open('ab') as stream:
                stream.write(b'changed')
            with self.assertRaisesRegex(RuntimeError, 'file changed'):
                verify_corpus(root, sha)

    def test_fixture_set_and_wav_digest_cannot_be_replaced(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.make_corpus(root)
            manifest = root / 'manifest.json'
            data = json.loads(manifest.read_text(encoding='utf-8'))
            data['files']['silence.wav']['sha256'] = '0' * 64
            manifest.write_text(json.dumps(data), encoding='utf-8')
            with self.assertRaisesRegex(RuntimeError, 'WAV digest'):
                verify_corpus(root, self.bind(root))
            del data['files']['silence.wav']
            manifest.write_text(json.dumps(data), encoding='utf-8')
            with self.assertRaisesRegex(RuntimeError, 'fixture set'):
                verify_corpus(root, self.bind(root))


if __name__ == '__main__':
    unittest.main()
