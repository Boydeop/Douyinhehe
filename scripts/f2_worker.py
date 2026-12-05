"""Isolated F2 adapter. Bundled as a separate executable to avoid dependency conflicts.

F2 only receives explicitly supplied public Douyin URLs. No credentials are passed
on the command line. Never treat a successful import as verified website access.
"""
from __future__ import annotations

import argparse
import sys
import json
import os
import tempfile
from pathlib import Path
from urllib.parse import urlsplit



def validate_source_url(url: str, mode: str) -> None:
    parsed = urlsplit(url)
    host = (parsed.hostname or "").lower()
    if (parsed.scheme != "https" or parsed.username or parsed.password or parsed.port or
            host not in {"douyin.com", "www.douyin.com", "v.douyin.com", "v.iesdouyin.com"}):
        raise ValueError("Chỉ hỗ trợ URL Douyin HTTPS hoặc link chia sẻ chính thức")
    if mode == "post" and not parsed.path.startswith("/user/"):
        raise ValueError("Chế độ post yêu cầu URL hồ sơ Douyin")

def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        if stream is not None and hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description="Douyinhehe channel downloader")
    parser.add_argument("--doctor", action="store_true")
    parser.add_argument("--mode", choices=("one", "post"), default="post")
    parser.add_argument("--url")
    parser.add_argument("--path")
    parser.add_argument("--max-counts", type=int, default=50)
    parser.add_argument("--result-file")
    args = parser.parse_args()
    import f2

    if args.doctor:
        # Confirm the actual Douyin command is bundled, not only f2.__init__.
        from f2.cli.cli_commands import main as _cli
        from f2.apps.douyin import cli as _douyin_cli
        if not hasattr(_cli, "main") or not hasattr(_douyin_cli, "douyin"):
            raise RuntimeError("Thiếu lệnh Douyin trong bản đóng gói F2.")
        print("F2/Douyin command ready:", getattr(f2, "__version__", "unknown"))
        return 0

    if not args.url or not args.path or not args.result_file or not 0 <= args.max_counts <= 5000:
        parser.error("Cần URL, thư mục và số lượng video từ 0 đến 5000")
    try:
        validate_source_url(args.url, args.mode)
    except ValueError as exc:
        parser.error(str(exc))

    folder = Path(args.path).resolve()
    folder.mkdir(parents=True, exist_ok=True)
    from f2.cli.cli_commands import main as f2_cli
    cli_args = ["dy", "--mode", args.mode, "--url", args.url, "--path", str(folder)]
    if args.mode == "post" and args.max_counts:
        cli_args.extend(["--max-counts", str(args.max_counts)])
    f2_cli.main(args=cli_args, standalone_mode=False)
    write_results(folder, Path(args.result_file))
    return 0


def write_results(folder: Path, result_file: Path) -> None:
    """Scan only this invocation's fresh directory, never the user's download history."""
    files = []
    for candidate in folder.rglob('*.mp4'):
        if candidate.is_file() and candidate.stat().st_size >= 1024:
            resolved = candidate.resolve()
            if resolved.is_relative_to(folder.resolve()):
                files.append(str(resolved.relative_to(folder.resolve())))
        if len(files) > 5000:
            raise ValueError('F2 result exceeds 5000 videos')
    payload = json.dumps({'version': 1, 'files': sorted(files)}, ensure_ascii=False)
    result_file.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode='w', encoding='utf-8', dir=result_file.parent,
                                         delete=False, suffix='.tmp') as stream:
            temporary = Path(stream.name)
            stream.write(payload)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, result_file)
    finally:
        if temporary:
            temporary.unlink(missing_ok=True)


if __name__ == "__main__":
    raise SystemExit(main())
