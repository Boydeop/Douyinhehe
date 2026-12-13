"""Recording boundary for an original dataclass unsupported by bridge 5.2.0.

This adapter contains no replacement behavior: every answer is computed by the
unchanged application. It is temporary migration scaffolding, not shipped code.
"""
from douyinhehe.affiliate import Metrics


def metrics(value: dict) -> dict:
    return Metrics(**value).as_dict()
