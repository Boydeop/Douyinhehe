"""Run a Python check and retain its failure details in GitHub annotations."""
from __future__ import annotations

import subprocess
import sys


def main() -> int:
    result = subprocess.run(
        [sys.executable, *sys.argv[1:]],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    print(result.stdout)
    if result.returncode:
        tail = result.stdout[-12000:]
        for offset in range(0, len(tail), 4000):
            message = tail[offset:offset + 4000]
            message = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
            print("::error title=Python check failure::" + message)
    return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
