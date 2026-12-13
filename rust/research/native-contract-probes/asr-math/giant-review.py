import json,subprocess,tempfile,os
from pathlib import Path
BINARY='/workspace/scratch/douyin-asr-target/debug/math_oracle'
MAX=2**64-1;EDGE=18446744073709550590
cases=[]
for n in [EDGE-3,EDGE-2,EDGE-1,EDGE,EDGE+1,EDGE+2,MAX-1,MAX]:
 for feature in [0,80,MAX]:cases.append({'feature_size':feature,'n_fft':n})
cases.extend([{'n_fft':MAX,'hop_length':0,'sampling_rate':0},{'n_fft':MAX,'sampling_rate':0},{'n_fft':0,'feature_size':MAX},{'n_fft':EDGE-1,'feature_size':2**60},{'n_fft':EDGE,'feature_size':2**60}])
ORIGINAL='''import json,sys,resource,numpy as np
from faster_whisper.feature_extractor import FeatureExtractor
resource.setrlimit(resource.RLIMIT_AS,(2*1024**3,2*1024**3))
out=[]
for config in json.load(sys.stdin):
 row={}
 try:
  model=FeatureExtractor(**config);row['filters']={'ok':{'rows':int(model.mel_filters.shape[0]),'columns':int(model.mel_filters.shape[1])}}
 except Exception as e:row['filters']={'error':{'kind':type(e).__name__,'message':str(e)}}
 try:
  model=FeatureExtractor(**config);result=model(np.array([1.0],dtype=np.float32));row['features']={'ok':{'rows':int(result.shape[0]),'columns':int(result.shape[1])}}
 except Exception as e:row['features']={'error':{'kind':type(e).__name__,'message':str(e)}}
 out.append(row)
print(json.dumps(out))
'''
env=os.environ|{'OPENBLAS_NUM_THREADS':'1'}
def original():
 p=subprocess.run(['/workspace/Douyinhehe/.venv/bin/python','-c',ORIGINAL],input=json.dumps(cases),text=True,capture_output=True,env=env,timeout=30);assert p.returncode==0,p.stderr;return json.loads(p.stdout)
a=original();b=original();assert a==b
rows=[]
with tempfile.TemporaryDirectory(prefix='math-giant-review-') as td:
 root=Path(td);(root/'one.f32').write_bytes(b'\0\0\x80?')
 for i,(config,want) in enumerate(zip(cases,a)):
  (root/'config.json').write_text(json.dumps(config))
  for mode in ['filters','features']:
   args=[BINARY,'--mode',mode,'--config',str(root/'config.json'),'--output',str(root/f'{i}-{mode}.f32')]
   if mode=='features':args+=['--input',str(root/'one.f32'),'--blas','/workspace/Douyinhehe/.venv/lib/python3.12/site-packages/numpy.libs/libscipy_openblas64_-4b78795a.so']
   p=subprocess.run(args,capture_output=True,text=True,env=env,timeout=10)
   got=json.loads(p.stdout)
   actual=got if 'error' in got else {'ok':{'rows':got['rows'],'columns':got['columns']}}
   rows.append({'config':config,'mode':mode,'original':want[mode],'native':actual,'matched':want[mode]==actual,'native_status':p.returncode})
print(json.dumps({'original_stable_twice':True,'checks':len(rows),'matched':sum(r['matched'] for r in rows),'differences':[r for r in rows if not r['matched']],'results':rows},indent=2))
