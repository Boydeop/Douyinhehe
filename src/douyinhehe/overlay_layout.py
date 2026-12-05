"""Measured, lossless CTA layout shared by rendering and desktop previews."""
from __future__ import annotations

from dataclasses import dataclass
from functools import lru_cache
import unicodedata
from typing import TypeAlias

from PIL import ImageFont

Font: TypeAlias = ImageFont.FreeTypeFont | ImageFont.ImageFont


@lru_cache(maxsize=1)
def font_path() -> str | None:
    options = ('C:/Windows/Fonts/arialbd.ttf', 'C:/Windows/Fonts/arial.ttf', 'C:/Windows/Fonts/msyh.ttc',
               '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 'DejaVuSans.ttf')
    for path in options:
        try:
            ImageFont.truetype(path, size=18)
            return path
        except OSError:
            continue
    return None


@lru_cache(maxsize=128)
def cached_font(path: str | None, size: int) -> Font:
    return ImageFont.truetype(path, size=size) if path else ImageFont.load_default()


def font(size: int) -> Font:
    return cached_font(font_path(), size)


@dataclass(frozen=True)
class TextLine:
    text: str
    x: int
    y: int
    bounds: tuple[int, int, int, int]


@dataclass(frozen=True)
class CTALayout:
    font_size: int
    lines: tuple[TextLine, ...]
    background: tuple[int, int, int, int] | None
    reduced: bool = False


def _width(value: str, face: Font) -> float:
    left, _, right, _ = face.getbbox(value)
    return float(right - left)


def _wrap(text: str, face: Font, width: int) -> list[str]:
    lines: list[str] = []
    current = ''
    for word in text.split():
        candidate = current + ' ' + word if current else word
        if _width(candidate, face) <= width:
            current = candidate
            continue
        if current:
            lines.append(current)
            current = ''
        # Split only an over-wide word, keeping combining marks with their base.
        clusters: list[str] = []
        for char in word:
            if unicodedata.combining(char) and clusters:
                clusters[-1] += char
            else:
                clusters.append(char)
        for cluster in clusters:
            candidate = current + cluster
            if current and _width(candidate, face) > width:
                lines.append(current)
                current = cluster
            else:
                current = candidate
    if current:
        lines.append(current)
    return lines


@lru_cache(maxsize=256)
def layout_cta(text: str, width: int, height: int, requested_size: int = 40,
               position: str = 'bottom') -> CTALayout:
    """Fit every non-whitespace character; reduce the font, never truncate lines."""
    if len(text) > 140:
        raise ValueError('CTA tối đa 140 ký tự.')
    if width < 256 or height < 256 or not 18 <= requested_size <= 90 or position not in {'bottom','center'}:
        raise ValueError('Khung/kích thước CTA không hợp lệ.')
    if not text.strip():
        return CTALayout(requested_size, (), None)
    pad = max(8, int(width * .05))
    inset = max(6, min(20, int(width * .02)))
    bottom_margin = max(8, int(min(width, height) * .05))
    inner_width = width - 2 * (pad + inset)
    available_height = height // 2

    def measure(size: int):
        face = font(size)
        lines = _wrap(text, face, inner_width)
        boxes = [face.getbbox(line) for line in lines]
        gap = max(2, size // 4)
        body_height = sum(box[3] - box[1] for box in boxes) + gap * max(0, len(lines) - 1)
        fits = body_height + 2 * inset <= available_height and all(box[2] - box[0] <= inner_width for box in boxes)
        return fits, lines, boxes, body_height, gap

    best = None
    low, high = 10, requested_size
    while low <= high:
        size = (low + high) // 2
        measured = measure(size)
        if measured[0]:
            best = (size, measured)
            low = size + 1
        else:
            high = size - 1
    if best is None:
        raise ValueError('CTA không vừa khung. Hãy rút ngắn nội dung hoặc chọn khung lớn hơn.')
    size, (_, lines, boxes, body_height, gap) = best
    panel_height = body_height + 2 * inset
    top = (height - panel_height) // 2 if position == 'center' else height - bottom_margin - panel_height
    y = top + inset
    positioned = []
    for line, box in zip(lines, boxes):
        line_height = box[3] - box[1]
        x = pad + inset
        positioned.append(TextLine(line, x - box[0], y - box[1], (x, y, x + box[2] - box[0], y + line_height)))
        y += line_height + gap
    return CTALayout(size, tuple(positioned), (pad, top, width - pad, top + panel_height), size < requested_size)
