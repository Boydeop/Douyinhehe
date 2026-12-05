"""Display geometry, revision snapshots and per-invocation F2 result contracts."""
from fractions import Fraction
import json
from pathlib import Path
import shutil
import subprocess
from types import SimpleNamespace

import pytest

from douyinhehe.video_geometry import video_geometry
from douyinhehe.projects import ProjectVersions


@pytest.mark.parametrize('sar,rotation,expected', [('1:1',0,'9:16'),('2:1',0,'9:8'),
    ('1:1',90,'16:9'),('2:1',90,'8:9'),('1:1',180,'9:16'),('1:1',270,'16:9'),
    ('N/A',0,'9:16')])
def test_display_geometry_uses_sar_and_rotation(sar,rotation,expected):
    geometry=video_geometry({'streams':[{'codec_type':'video','width':720,'height':1280,
        'sample_aspect_ratio':sar,'side_data_list':[{'rotation':rotation}]}]})
    assert geometry.aspect_label==expected
    assert geometry.to_dict()['storage_width']==720
    assert geometry.to_dict()['rotation_ccw_degrees']==rotation


def test_project_revisions_detach_inflight_and_saved_snapshots():
    original={'clips':[{'brightness':.2}]}
    state=ProjectVersions(original)
    saving=state.begin_save(original)
    original['clips'][0]['brightness']=.4
    current=state.capture(original)
    assert current.revision>saving.revision
    state.finish_save(saving)
    assert state.saving is None
    assert state.saved.payload['clips'][0]['brightness']==.2
    assert state.current.payload['clips'][0]['brightness']==.4


def test_f2_client_uses_result_manifest_without_scanning_old_history(tmp_path,monkeypatch):
    import douyinhehe.downloader as downloader
    from scripts.f2_worker import write_results
    root=tmp_path/'downloads'
    root.mkdir()
    old=root/'old.mp4'
    old.write_bytes(b'x'*2048)
    worker=tmp_path/'worker.exe'
    worker.touch()
    monkeypatch.setattr(downloader,'f2_worker_executable',lambda:worker)
    original_rglob=Path.rglob
    def no_history_scan(path,pattern):
        assert path.resolve()!=root.resolve(), 'Client scanned the historical download tree'
        return original_rglob(path,pattern)
    monkeypatch.setattr(Path,'rglob',no_history_scan)
    scopes=[]
    def run(command,**kwargs):
        session=Path(command[command.index('--path')+1])
        scopes.append(session)
        assert session.parent==root and session!=root
        file=session/'creator'/'new.mp4'
        file.parent.mkdir()
        file.write_bytes(b'n'*2048)
        write_results(session,Path(command[command.index('--result-file')+1]))
        return SimpleNamespace(returncode=0,stdout='',stderr='')
    monkeypatch.setattr(downloader,'run_process',run)
    monkeypatch.setattr(downloader,'_verify_downloaded_media',lambda files,folder:files)
    first=downloader._download_video_f2('https://v.douyin.com/fixture',root,None)
    second=downloader._download_video_f2('https://v.douyin.com/fixture',root,None)
    assert first[0]!=second[0] and first[0].name=='new.mp4'
    assert old.read_bytes()==b'x'*2048
    assert len(scopes)==2


@pytest.mark.parametrize('values',[['../outside.mp4'],['/tmp/outside.mp4'],[3]])
def test_f2_result_paths_are_validated_instead_of_trusted(tmp_path,monkeypatch,values):
    import douyinhehe.downloader as downloader
    worker=tmp_path/'worker.exe'
    worker.touch()
    monkeypatch.setattr(downloader,'f2_worker_executable',lambda:worker)
    def run(command,**kwargs):
        result=Path(command[command.index('--result-file')+1])
        result.write_text(json.dumps({'version':1,'files':values}),encoding='utf-8')
        return SimpleNamespace(returncode=0,stdout='',stderr='')
    monkeypatch.setattr(downloader,'run_process',run)
    with pytest.raises(RuntimeError,match='không ghi video MP4 mới'):
        downloader._download_video_f2('https://v.douyin.com/fixture',tmp_path/'downloads',None)


@pytest.mark.skipif(not shutil.which('ffmpeg') or not shutil.which('ffprobe'),reason='FFmpeg unavailable')
@pytest.mark.parametrize('sar,rotation,expected',[('2',0,'9:8'),('1',90,'16:9'),('2',90,'8:9')])
def test_real_media_preflight_and_normalized_preview_render_agree(tmp_path,sar,rotation,expected):
    from PIL import Image
    from douyinhehe.delivery import delivery_preflight
    from douyinhehe.media import EditPreset,render_video,probe_video
    from douyinhehe.studio_engine import extract_preview_frame
    source=tmp_path/'source.mp4'
    subprocess.run(['ffmpeg','-v','error','-y','-f','lavfi','-i','color=white:size=720x1280:rate=5:duration=0.5',
        '-vf',f'setsar={sar}','-c:v','libx264','-threads','1',str(source)],check=True,timeout=30)
    if rotation:
        rotated=tmp_path/'rotated.mp4'
        subprocess.run(['ffmpeg','-v','error','-y','-display_rotation',str(rotation),'-i',str(source),
            '-c','copy',str(rotated)],check=True,timeout=30)
        source=rotated
    result=delivery_preflight(source,credit='Nguồn và affiliate',platform='youtube')
    assert result['geometry']['display_aspect_ratio']==expected
    assert any('9:16' in warning for warning in result['warnings'])
    preview=extract_preview_frame(source,tmp_path/'frame.png',seconds=.1,fit='pad',width=360,height=640)
    output=render_video(source,tmp_path/'render.mp4',EditPreset(width=360,height=640,fit='pad',trim_end=.4))
    output_geometry=video_geometry(probe_video(output))
    assert output_geometry.sar==Fraction(1) and output_geometry.rotation_ccw==0
    assert output_geometry.aspect_label=='9:16'
    pixels=subprocess.run(['ffmpeg','-v','error','-ss','0.1','-i',str(output),'-frames:v','1',
        '-f','rawvideo','-pix_fmt','rgb24','-'],capture_output=True,check=True,timeout=30).stdout
    with Image.open(preview) as image:
        for x,y in ((180,10),(180,320),(10,320)):
            actual=tuple(pixels[(y*360+x)*3:(y*360+x)*3+3])
            assert max(abs(a-b) for a,b in zip(actual,image.getpixel((x,y))[:3]))<12


def test_f2_worker_main_writes_versioned_relative_results(tmp_path,monkeypatch):
    import sys
    from types import ModuleType
    from scripts import f2_worker
    session=tmp_path/'session'
    session.mkdir()
    result=tmp_path/'result.json'
    f2=ModuleType('f2')
    cli=ModuleType('f2.cli')
    commands=ModuleType('f2.cli.cli_commands')
    def invoke(*,args,standalone_mode):
        assert standalone_mode is False and '--result-file' not in args
        output=Path(args[args.index('--path')+1])/'creator'
        output.mkdir()
        (output/'one.mp4').write_bytes(b'x'*2048)
        (output/'partial.mp4').write_bytes(b'')
    commands.main=SimpleNamespace(main=invoke)
    monkeypatch.setitem(sys.modules,'f2',f2)
    monkeypatch.setitem(sys.modules,'f2.cli',cli)
    monkeypatch.setitem(sys.modules,'f2.cli.cli_commands',commands)
    monkeypatch.setattr(sys,'argv',['worker','--mode','post','--url','https://www.douyin.com/user/fixture',
        '--path',str(session),'--result-file',str(result),'--max-counts','2'])
    assert f2_worker.main()==0
    payload=json.loads(result.read_text(encoding='utf-8'))
    assert payload['version']==1 and [Path(path) for path in payload['files']]==[Path('creator')/'one.mp4']


@pytest.mark.skipif(not shutil.which('ffmpeg') or not shutil.which('ffprobe'),reason='FFmpeg unavailable')
def test_rotated_anamorphic_content_keeps_orientation_after_export(tmp_path):
    from PIL import Image
    from douyinhehe.media import EditPreset,render_video
    from douyinhehe.studio_engine import extract_preview_frame
    source=tmp_path/'source.mp4'
    rotated=tmp_path/'rotated.mp4'
    subprocess.run(['ffmpeg','-v','error','-y','-f','lavfi','-i',
        'color=red:size=720x1280:rate=5:duration=0.5','-vf',
        'drawbox=x=360:y=0:w=360:h=1280:color=blue:t=fill,setsar=2','-c:v','libx264','-threads','1',str(source)],
        check=True,timeout=30)
    subprocess.run(['ffmpeg','-v','error','-y','-display_rotation','90','-i',str(source),'-c','copy',str(rotated)],
        check=True,timeout=30)
    image=extract_preview_frame(rotated,tmp_path/'frame.png',seconds=.1,fit='pad',width=360,height=640)
    output=render_video(rotated,tmp_path/'out.mp4',EditPreset(width=360,height=640,fit='pad',trim_end=.4))
    raw=subprocess.run(['ffmpeg','-v','error','-ss','0.1','-i',str(output),'-frames:v','1',
        '-f','rawvideo','-pix_fmt','rgb24','-'],capture_output=True,check=True,timeout=30).stdout
    with Image.open(image) as preview:
        for y,channel in ((150,2),(490,0)):
            pixel=tuple(raw[(y*360+180)*3:(y*360+180)*3+3])
            assert pixel[channel]>200 and preview.getpixel((180,y))[channel]>200
