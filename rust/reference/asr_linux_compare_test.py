import json
from pathlib import Path
from types import SimpleNamespace
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from asr_ci_config import AUDIO_NAMES, MODEL, REVISION, pinned_model_info
from asr_linux_compare import compare


class CiCompareTests(unittest.TestCase):
    def test_model_lookup_is_pinned_and_rejects_other_revision(self):
        with patch("asr_ci_config.MODEL", MODEL):
            api = unittest.mock.Mock()
            api.model_info.return_value = SimpleNamespace(sha=REVISION)
            pinned_model_info(api)
            api.model_info.assert_called_once_with(MODEL, revision=REVISION, files_metadata=True)
            api.model_info.return_value = SimpleNamespace(sha="a" * 40)
            with self.assertRaises(RuntimeError):
                pinned_model_info(api)

    def test_timeout_does_not_hide_remaining_cases(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "asr_oracle"
            binary.write_bytes(b"test-only")
            calls = []

            def child(command, *, check, timeout):
                folder = Path(command[command.index("--output-dir") + 1])
                calls.append(folder)
                saved = json.loads((root / "summary.json").read_text())
                self.assertEqual(len(saved["cases"]), len(calls) - 1)
                if len(calls) == 1:
                    raise subprocess.TimeoutExpired(command, timeout)
                folder.mkdir(parents=True, exist_ok=True)
                (folder / "asr-parity.json").write_text(json.dumps({
                    "status": "pass", "original_stable": True, "exact_match": True,
                    "original": [{"status": "ok"}] * 2, "native": {"status": "ok"},
                }))
                return SimpleNamespace(returncode=0)

            with patch("asr_linux_compare.subprocess.run", side_effect=child):
                self.assertEqual(compare(binary, root, root, root, root), 1)
            summary = json.loads((root / "summary.json").read_text())
            self.assertEqual(len(summary["cases"]), 2 * len(AUDIO_NAMES))
            self.assertEqual(summary["failures"], [f"vad/{AUDIO_NAMES[0]}"])
            self.assertEqual(summary["cases"][0]["error"], "comparison timed out")


if __name__ == "__main__":
    unittest.main()
