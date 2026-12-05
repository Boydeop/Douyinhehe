"""Small editor operations that can be unit tested without Qt installed."""
from __future__ import annotations

from dataclasses import dataclass, replace
from pathlib import Path
from typing import Mapping, Any

from .assets import AssetRef
from .media import EditPreset
from .studio_engine import MaskRegion, parse_regions


@dataclass(frozen=True)
class FrameContext:
    clip: Path
    seconds: float
    output_size: tuple[int, int]
    fit: str
    generation: int
    source_generation: int


@dataclass(frozen=True)
class ExportFailure:
    source: Path
    error: str


@dataclass(frozen=True)
class ExportResult:
    outputs: tuple[Path, ...] = ()
    failures: tuple[ExportFailure, ...] = ()


@dataclass(frozen=True)
class ClipEditState:
    """Immutable clip settings, independent of Qt widget indices."""
    output_size: tuple[int, int]
    fit_mode: str
    mask_mode: str
    brightness: float = 0
    contrast: float = 1
    saturation: float = 1
    trim_start: float = 0
    trim_end: float = 0
    masks: tuple[MaskRegion, ...] = ()
    cta: str = ""
    source_url: str = ""
    subtitle: str = ""
    voice: str = ""
    subtitle_asset: AssetRef | None = None
    voice_asset: AssetRef | None = None

    @classmethod
    def from_mapping(cls, state: Mapping[str, Any]) -> "ClipEditState":
        size = state["output_size"]
        if (not isinstance(size, (tuple, list)) or len(size) != 2 or
                any(type(n) is not int for n in size)):
            raise ValueError("Khung hình video không hợp lệ.")
        return cls(
            output_size=(size[0], size[1]), fit_mode=state["fit_mode"], mask_mode=state["mask_mode"],
            brightness=float(state["brightness"]), contrast=float(state["contrast"]),
            saturation=float(state["saturation"]), trim_start=float(state["trim_start"]),
            trim_end=float(state["trim_end"]), masks=parse_regions(state["masks"]),
            cta=str(state["cta"]), source_url=str(state["source_url"]),
            subtitle=str(state["subtitle"]), voice=str(state["voice"]),
        )

    def preset(self) -> EditPreset:
        preset = EditPreset(
            width=self.output_size[0], height=self.output_size[1], fit=self.fit_mode,
            brightness=self.brightness, contrast=self.contrast, saturation=self.saturation,
            cta=self.cta.strip(), original_url=self.source_url.strip(),
            subtitle=Path(self.subtitle).expanduser() if self.subtitle.strip() else None,
            narration=Path(self.voice).expanduser() if self.voice.strip() else None,
            subtitle_asset=self.subtitle_asset, narration_asset=self.voice_asset,
            masks=tuple(replace(region, mode=self.mask_mode) for region in self.masks),
            trim_start=self.trim_start, trim_end=self.trim_end or None,
        )
        preset.validate()
        return preset


def preset_from_editor_state(state: ClipEditState | dict | None) -> EditPreset:
    """Accept typed snapshots and legacy dictionary callers."""
    if isinstance(state, dict):
        state = ClipEditState.from_mapping(state)
    if not isinstance(state, ClipEditState):
        raise ValueError("Thiếu cấu hình chỉnh sửa cho clip.")
    return state.preset()


def clip_duration(info: dict) -> float:
    """Duration may come from the container format or an individual video stream."""
    values = [info.get("format", {}).get("duration")]
    values.extend(s.get("duration") for s in info.get("streams", ()) if s.get("codec_type") == "video")
    for value in values:
        try:
            duration = float(value)
            if 0 < duration < 86400:
                return duration
        except (TypeError, ValueError):
            pass
    return 0.0


def safe_output_path(folder: Path, source: Path, reserved: set[Path] | None = None) -> Path:
    """Allocate a name without overwriting the source, exports or concurrent selections."""
    folder, source = Path(folder).resolve(), Path(source).resolve()
    reserved = reserved if reserved is not None else set()
    for index in range(1, 10001):
        suffix = "_edited" if index == 1 else f"_edited_{index}"
        target = folder / (source.stem + suffix + ".mp4")
        if target != source and target not in reserved and not target.exists():
            reserved.add(target)
            return target
    raise RuntimeError("Thư mục xuất đã có quá nhiều tên trùng.")


def preview_preset(preset: EditPreset, *, source_duration: float = 0.0) -> EditPreset:
    """A preview is at most five seconds and uses reduced spatial resolution."""
    start = preset.trim_start
    end = start + 5.0
    if preset.trim_end is not None:
        end = min(end, preset.trim_end)
    if source_duration:
        end = min(end, source_duration)
    if end - start < 0.12:
        raise ValueError("Điểm cắt vượt thời lượng video; không thể tạo xem trước.")
    if preset.width > preset.height:
        size = (640, 360)
    elif preset.width == preset.height:
        size = (480, 480)
    else:
        size = (360, 640)
    return replace(preset, width=size[0], height=size[1], trim_end=end, encoder_preset="veryfast",
                   overlay_size=preset.overlay_size or (preset.width, preset.height))


def seconds_label(milliseconds: int) -> str:
    secs = max(0, int(milliseconds) // 1000)
    return f"{secs // 60:02d}:{secs % 60:02d}"
