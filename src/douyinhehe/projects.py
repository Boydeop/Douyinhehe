"""Validated local project documents containing references and per-clip edits."""
from __future__ import annotations

import json
from dataclasses import asdict, dataclass
from pathlib import Path

from .assets import AssetRef
from .editor_ops import ClipEditState
from .file_ops import atomic_write_text


def state_to_dict(state: ClipEditState) -> dict:
    result = asdict(state)
    for name in ("voice_asset", "subtitle_asset"):
        asset = getattr(state, name)
        result[name] = asset.to_dict() if asset else None
    return result


def state_from_dict(value: dict) -> ClipEditState:
    state = ClipEditState.from_mapping(value)
    from dataclasses import replace
    for name in ("voice_asset", "subtitle_asset"):
        if value.get(name):
            asset = AssetRef.from_dict(value[name])
            asset.verify()
            state = replace(state, voice_asset=asset) if name == "voice_asset" else replace(state, subtitle_asset=asset)
    state.preset()
    return state


def save_project(path: Path, payload: dict) -> None:
    atomic_write_text(path, json.dumps({"version": 1, **payload}, ensure_ascii=False, indent=2))


def load_project(path: Path) -> dict:
    if path.stat().st_size > 10_000_000:
        raise ValueError("Project vượt giới hạn 10 MB.")
    value = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(value, dict) or value.get("version") != 1:
        raise ValueError("Phiên bản project không được hỗ trợ.")
    clips = value.get("clips")
    if not isinstance(clips, list) or len(clips) > 500:
        raise ValueError("Danh sách clip trong project không hợp lệ.")
    result = []
    seen = set()
    for clip in clips:
        source = Path(clip["path"]).expanduser().resolve()
        if not source.is_file():
            raise FileNotFoundError(f"Thiếu video của project: {source}")
        if source in seen:
            raise ValueError("Project chứa video trùng.")
        seen.add(source)
        result.append((source, state_from_dict(clip["state"])))
    return {"clips": result, "output_folder": str(value.get("output_folder", ""))}


@dataclass(frozen=True)
class ProjectSnapshot:
    revision: int
    payload: dict


class ProjectVersions:
    """Detached current, in-flight and saved snapshots, revised when state is captured."""
    def __init__(self, payload: dict):
        from copy import deepcopy
        self.current = ProjectSnapshot(0, deepcopy(payload))
        self.saved = self.current
        self.saving: ProjectSnapshot | None = None

    def capture(self, payload: dict) -> ProjectSnapshot:
        from copy import deepcopy
        if payload != self.current.payload:
            self.current = ProjectSnapshot(self.current.revision + 1, deepcopy(payload))
        return self.current

    def begin_save(self, payload: dict) -> ProjectSnapshot:
        self.saving = self.capture(payload)
        return self.saving

    def finish_save(self, snapshot: ProjectSnapshot) -> None:
        self.saved = snapshot
        if self.saving is snapshot:
            self.saving = None

    def abort_save(self, snapshot: ProjectSnapshot) -> None:
        if self.saving is snapshot:
            self.saving = None
