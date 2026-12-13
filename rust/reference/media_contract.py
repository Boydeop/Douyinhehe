"""JSON-safe behavior boundary around unchanged media domain functions, for migration evidence only."""
import json
from dataclasses import asdict
from pathlib import Path
from douyinhehe.media import EditPreset, build_edit_command, safe_source_metadata
from douyinhehe.video_geometry import video_geometry, normalization_filter
from douyinhehe.studio_engine import MaskRegion, mask_filter_chain
from douyinhehe.overlay_layout import layout_cta, font
from douyinhehe.downloader import parse_douyin_urls

def media_contract(payload: dict) -> dict:
    operation = payload.get('op','')
    if operation == 'geometry':
        result = video_geometry(payload['metadata']).to_dict()
    elif operation == 'geometry-filter':
        result = normalization_filter(video_geometry(payload['metadata']))
    elif operation == 'bounds':
        result = font(payload.get('font_size',40)).getbbox(payload.get('text',''))
    elif operation == 'layout':
        result = asdict(layout_cta(payload.get('text',''),payload.get('width',1080),payload.get('height',1920),payload.get('font_size',40),payload.get('position','bottom')))
    elif operation == 'safe-source':
        result = safe_source_metadata(payload.get('url',''))
    elif operation == 'urls':
        result = parse_douyin_urls(payload.get('text',''))
    elif operation == 'masks':
        regions = [MaskRegion(**row) for row in payload['regions']]
        result = mask_filter_chain(payload.get('start','v1'), regions,payload.get('width',1080),payload.get('height',1920))
    elif operation == 'command':
        kwargs = dict(payload['preset'])
        kwargs['masks'] = [MaskRegion(**row) for row in kwargs.get('masks',[])]
        preset = EditPreset(**kwargs)
        # Match the explicit default thread setting used by the contract inputs.
        from douyinhehe.resources import configure_threads
        configure_threads(payload.get('threads',2))
        geometry = video_geometry(payload['metadata']) if isinstance(payload.get('metadata'),dict) else None
        result = build_edit_command(Path(payload.get('source','source.mp4')),Path('output.mp4'),Path('overlay.png'),preset,'ffmpeg',geometry=geometry)
    else:
        raise ValueError('Unknown media oracle operation')
    return json.loads(json.dumps(result,ensure_ascii=False))
