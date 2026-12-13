import dataclasses,sys,json,subprocess,os
sys.path.insert(0,'/workspace/Douyinhehe/src')
from douyinhehe.overlay_layout import layout_cta
font='/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'
p=subprocess.Popen(['/workspace/scratch/rust-anything-media-target/release/media_oracle'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,env=os.environ|{'DOUYINHEHE_FONT':font})
count=0
for sep in ['\x1c','\x1d','\x1e','\x1f','\xa0','\u2028','\t','\n']:
 for text in [sep,'A'+sep+'B',sep+'Giá tốt '+sep+'中文',('A'+sep+'B ')*12]:
  for width,height,size,position in [(256,256,90,'center'),(360,640,40,'bottom'),(1080,1920,18,'center')]:
   x={'op':'layout','text':text,'width':width,'height':height,'font_size':size,'position':position}
   try:expected={'ok':json.loads(json.dumps(dataclasses.asdict(layout_cta(text,width,height,size,position)),ensure_ascii=False))}
   except Exception as e:expected={'error':{'kind':type(e).__name__,'message':str(e)}}
   p.stdin.write(json.dumps(x)+'\n');p.stdin.flush();actual=json.loads(p.stdout.readline())
   assert actual==expected,(x,expected,actual)
   count+=1
p.stdin.close();p.wait();print(json.dumps({'matched':count,'source':'unchanged overlay_layout.layout_cta','separators':8,'font':font}))
