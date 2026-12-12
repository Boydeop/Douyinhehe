"""Record unchanged Python domain/command behavior; migration-only oracle, never application runtime."""
import json
from dataclasses import asdict
from pathlib import Path
from douyinhehe.overlay_layout import font, layout_cta
from douyinhehe.media import EditPreset, build_edit_command,safe_source_metadata
from douyinhehe.video_geometry import video_geometry,normalization_filter
from douyinhehe.studio_engine import MaskRegion,mask_filter_chain
from douyinhehe.downloader import parse_douyin_urls
root=Path(__file__).parent
cases=[]
def record(input,call):
 try: out={'ok':call()}
 except Exception as e: out={'error':{'kind':type(e).__name__,'message':str(e)}}
 cases.append({'input':input,**out})
for size in [10,18,29,40,65,90]:
 for text in ['Hello','CTA đủ chữ','Tiếng Việt','A','g',' ','厨房','a\u0301','AV','fij','Ánh sáng mới','Đồ dùng tốt cho nhà bếp','100% khuyến mãi','']:
  record({'op':'bounds','text':text,'font_size':size},lambda text=text,size=size:font(size).getbbox(text))
for width,height in [(256,256),(360,640),(640,360),(720,1280),(1080,1920)]:
 for text in ['CTA đủ chữ','Tìm sản phẩm trong phần mô tả và kiểm tra thông tin trước khi đặt hàng — đủ các chữ cuối cùng','x'*140,'a\u0301'*70,'','A'*141]:
  for size,position in [(40,'bottom'),(90,'center')]:
   record({'op':'layout','text':text,'width':width,'height':height,'font_size':size,'position':position},lambda text=text,width=width,height=height,size=size,position=position:asdict(layout_cta(text,width,height,size,position)))
for sar in ['1:1','2:1','1:2','N/A','0:1','bad']:
 for angle in [0,90,180,270,45,359.999,-90]:
  metadata={'streams':[{'codec_type':'video','width':720,'height':1280,'sample_aspect_ratio':sar,'side_data_list':[{'rotation':angle}]}]}
  record({'op':'geometry','metadata':metadata},lambda metadata=metadata:video_geometry(metadata).to_dict())
  record({'op':'geometry-filter','metadata':metadata},lambda metadata=metadata:normalization_filter(video_geometry(metadata)))
for url in ['', 'local://original','https://douyin.com/video/123?token=secret#stuff','https://www.douyin.com:443/video/abc','http://douyin.com/video/abc','https://user:pass@douyin.com/secret','https://other.net/test']:
 record({'op':'safe-source','url':url},lambda url=url:safe_source_metadata(url))
for fit in ['crop','pad','blur']:
 for brightness,saturation,start,end in [(0.0,1.0,0.0,None),(.2,0,1.,2.),(-.5,2.,0,3.)]:
  kwargs=dict(width=360,height=640,fit=fit,brightness=brightness,saturation=saturation,trim_start=start,trim_end=end,masks=[MaskRegion(.1,.7,.8,.1,'blur'),MaskRegion(.2,.2,.2,.2,'solid')])
  payload={**kwargs,'masks':[asdict(r)for r in kwargs['masks']]}
  record({'op':'command','preset':payload,'threads':2,'source':'source.mp4'},lambda kwargs=kwargs:build_edit_command(Path('source.mp4'),Path('output.mp4'),Path('overlay.png'),EditPreset(**kwargs),'ffmpeg'))
(root/'geometry-layout-cases.jsonl').write_text(''.join(json.dumps(c,ensure_ascii=False)+'\n'for c in cases))
print('recorded',len(cases),'cases')
