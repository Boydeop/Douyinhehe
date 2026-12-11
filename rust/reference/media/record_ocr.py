"""Offline model oracle. Run twice per case; preserve recordings, never adapt them to a port."""
import json
from pathlib import Path
from PIL import Image,ImageDraw,ImageFont
import numpy as np
from douyinhehe.ocr_support import _engine, detect_chinese_boxes
root=Path(__file__).parent/'ocr';root.mkdir(exist_ok=True)
font_path='/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc'
def canvas(width,height,lines,size=60,color='black'):
 image=Image.new('RGB',(width,height),'white');draw=ImageDraw.Draw(image);face=ImageFont.truetype(font_path,size)
 for x,y,text in lines:draw.text((x,y),text,font=face,fill=color)
 return image
images={
 'chinese':canvas(960,240,[(30,46,'厨房收纳 家居好物')],98),
 'blank':canvas(640,360,[]),
 'latin':canvas(960,240,[(30,46,'Hello world 12345')],76),
 'mixed':canvas(720,520,[(15,30,'厨房好物'),(28,180,'中文字幕 hello'),(80,350,'新款家居产品')],65),
 'small':canvas(320,180,[(5,80,'厨房收纳 好物')],26),
 'corners':canvas(640,400,[(0,0,'厨房'),(420,300,'好物')],70),
 'rotated180':canvas(720,320,[(20,90,'厨房收纳 家居好物')],65).rotate(180),
 'rotated90':canvas(720,320,[(20,90,'厨房收纳 家居好物')],65).rotate(90,expand=True),
 'narrow':canvas(1000,90,[(5,8,'厨房收纳 家居好物')],55),
 'grey':canvas(720,320,[(20,90,'厨房收纳 家居好物')],65,color='#a0a0a0'),
}
engine=_engine();cases=[]
for name,image in images.items():
 path=root/(name+'.png');image.save(path)
 def infer():
  r=engine(image)
  return [] if r is None or r.boxes is None else [{'corners':np.asarray(b).tolist(),'text':str(t),'confidence':float(s)}for b,t,s in zip(r.boxes,r.txts,r.scores)]
 first=infer();second=infer();assert first==second,(name,'unstable original')
 regions=detect_chinese_boxes(path)
 cases.append({'file':name+'.png','detections':first,'regions':regions})
 print(name,len(first),[d['text']for d in first],flush=True)
(root/'cases.json').write_text(json.dumps(cases,ensure_ascii=False,indent=2))
