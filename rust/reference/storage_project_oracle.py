"""Transparent pure project-value oracle; file/asset/preset checks are separate."""
from douyinhehe.editor_ops import ClipEditState
from douyinhehe.projects import state_to_dict


def normalize(value: dict) -> dict:
    return state_to_dict(ClipEditState.from_mapping(value))
