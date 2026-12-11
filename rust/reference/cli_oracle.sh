#!/bin/sh
# Preserve the virtual environment interpreter identity: canonicalizing its
# symlink to the base interpreter loses the installed application/dependencies.
ORACLE_REPOSITORY=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
exec "$ORACLE_REPOSITORY/.venv/bin/python" -m douyinhehe "$@"
