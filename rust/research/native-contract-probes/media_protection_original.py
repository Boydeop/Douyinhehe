import pathlib,sys,json
sys.path.insert(0,'src')
from douyinhehe.media import EditPreset,render_video
root=pathlib.Path('/tmp/native-review-probe/media');source=root/'source.mp4';target=root/'existing.mp4'
before=source.read_bytes(); errors={}
for key,out in [('same_source',source),('existing_output',target)]:
 try:render_video(source,out,EditPreset(width=360,height=640))
 except Exception as e:errors[key]=type(e).__name__
assert source.read_bytes()==before
assert target.read_bytes()==b'existing sentinel'
print(json.dumps(errors|{'source_intact':True,'existing_intact':True}))
