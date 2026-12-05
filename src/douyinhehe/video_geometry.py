"""Display geometry and the matching FFmpeg square-pixel/orientation normalization."""
from __future__ import annotations

from dataclasses import dataclass
from fractions import Fraction
import math


@dataclass(frozen=True)
class VideoGeometry:
    width: int
    height: int
    sar: Fraction
    rotation_ccw: float
    warnings: tuple[str, ...] = ()

    @property
    def display_size(self) -> tuple[float, float]:
        width, height = float(self.width * self.sar), float(self.height)
        angle = math.radians(self.rotation_ccw)
        return (abs(width * math.cos(angle)) + abs(height * math.sin(angle)),
                abs(width * math.sin(angle)) + abs(height * math.cos(angle)))

    @property
    def aspect(self) -> float:
        width, height = self.display_size
        return width / height

    @property
    def aspect_label(self) -> str:
        return str(Fraction(self.aspect).limit_denominator(10000)).replace('/', ':')

    def to_dict(self) -> dict:
        width, height = self.display_size
        return {'storage_width': self.width, 'storage_height': self.height,
                'sample_aspect_ratio': f'{self.sar.numerator}:{self.sar.denominator}',
                'rotation_ccw_degrees': self.rotation_ccw,
                'display_width': round(width, 3), 'display_height': round(height, 3),
                'display_aspect_ratio': self.aspect_label}


def video_geometry(metadata: dict) -> VideoGeometry:
    stream = next((s for s in metadata.get('streams', []) if s.get('codec_type') == 'video'), None)
    if stream is None:
        raise ValueError('Không có luồng video để tính hình học.')
    width, height = int(stream.get('width') or 0), int(stream.get('height') or 0)
    if width <= 0 or height <= 0:
        raise ValueError('Kích thước lưu trữ video không hợp lệ.')
    warnings = []
    raw_sar = stream.get('sample_aspect_ratio')
    try:
        sar = Fraction(str(raw_sar).replace(':','/')) if raw_sar not in (None, '', 'N/A') else Fraction(1)
        if sar <= 0:
            raise ValueError()
    except (ValueError, ZeroDivisionError):
        sar = Fraction(1)
        warnings.append('SAR không hợp lệ; đang giả định pixel vuông. Cần kiểm tra lại nguồn.')
    raw_rotation = next((row['rotation'] for row in stream.get('side_data_list', []) if 'rotation' in row),
                        stream.get('tags', {}).get('rotate', 0))
    try:
        rotation = float(raw_rotation)
        if not math.isfinite(rotation):
            raise ValueError()
        rotation %= 360
        # Avoid tiny floating residue in cardinal display matrices.
        nearest = round(rotation / 90) * 90
        if math.isclose(rotation, nearest, abs_tol=.01):
            rotation = nearest % 360
    except (ValueError, TypeError):
        rotation = 0
        warnings.append('Rotation không hợp lệ; cần kiểm tra hướng hiển thị.')
    return VideoGeometry(width, height, sar, rotation, tuple(warnings))


def normalization_filter(geometry: VideoGeometry | None = None) -> str:
    filters = ['scale=iw*sar:ih', 'setsar=1']
    rotation = geometry.rotation_ccw if geometry else 0
    if rotation == 90:
        filters.append('transpose=cclock')
    elif rotation == 180:
        filters.extend(('hflip','vflip'))
    elif rotation == 270:
        filters.append('transpose=clock')
    elif rotation:
        angle = f'{-rotation:.10g}*PI/180'
        filters.append(f'rotate={angle}:ow=rotw({angle}):oh=roth({angle}):c=black')
    return ','.join(filters)


def orientation_input_options(geometry: VideoGeometry) -> list[str]:
    # Apply rotation ourselves after SAR normalization and clear the display
    # matrix so the encoded output cannot rotate a second time in a player.
    return ['-noautorotate', '-display_rotation', '0'] if geometry.rotation_ccw else ['-noautorotate']
