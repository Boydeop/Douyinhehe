import sys,subprocess,json,tempfile,os
from pathlib import Path
sys.path.insert(0,'/workspace/Douyinhehe/src')
from douyinhehe.overlay_layout import layout_cta,font_path
with tempfile.TemporaryDirectory(prefix='overlay-fallback-review-') as folder:
 root=Path(folder);bad=root/'C:/Windows/Fonts/arialbd.ttf';bad.parent.mkdir(parents=True);bad.write_bytes(b'not a font')
 previous=os.getcwd();os.chdir(root)
 try:
  print('original',font_path(),layout_cta('CTA',360,640))
  env=os.environ.copy();env.pop('DOUYINHEHE_FONT',None)
  p=subprocess.run(['/workspace/scratch/rust-anything-media-target/release/media_oracle'],input=json.dumps({'op':'layout','text':'CTA','width':360,'height':640})+'\n',cwd=root,env=env,text=True,capture_output=True)
  print('native',p.returncode,p.stdout,p.stderr)
 finally:os.chdir(previous)
