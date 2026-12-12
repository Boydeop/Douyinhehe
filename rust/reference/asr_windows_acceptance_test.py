"""Orchestration fixtures only; no original app/corpus expectation is changed."""
import unittest

from asr_windows_acceptance import acceptance_failures, classify_case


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


if __name__ == '__main__':
    unittest.main()
