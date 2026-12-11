#!/usr/bin/env bash
# Keep the real exit status and expose bounded diagnostics as a check annotation.
set -uo pipefail
ci_log=$(mktemp)
trap 'rm -f "$ci_log"' EXIT
if "$@" >"$ci_log" 2>&1; then
  cat "$ci_log"
else
  status=$?
  cat "$ci_log"
  message=''
  while IFS= read -r line; do
    line=${line//%/%25}
    line=${line//$'\r'/%0D}
    message="${message}${line}%0A"
  done < <(tail -n 70 "$ci_log")
  printf '::error::%s\n' "$message"
  exit "$status"
fi
