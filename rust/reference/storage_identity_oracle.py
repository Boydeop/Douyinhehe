"""Transparent oracle for the persistent identity serialization in submissions.py.

This isolates json.dumps and SHA256 from the stateful request capture. It does
not waive asset verification, scheduling, integration ordering or database tests.
"""
import hashlib
import json


def identity(value: dict) -> dict:
    text = json.dumps(value, sort_keys=True, ensure_ascii=False)
    return {"serialized": text, "sha256": hashlib.sha256(text.encode("utf-8")).hexdigest()}
