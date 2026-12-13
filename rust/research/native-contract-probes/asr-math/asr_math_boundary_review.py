import json,tempfile,subprocess,struct
from pathlib import Path
binary='/workspace/scratch/rust-anything-media-target/release/math_oracle'
rows=[]
with tempfile.TemporaryDirectory(prefix='asr-math-review-') as td:
 root=Path(td);one=root/'one.f32';one.write_bytes(struct.pack('<f',1.))
 cases=[('mel_frequency_capacity',['--mode','filters','--config',str(root/'config.json')],{'feature_size':2**60,'n_fft':1}),('hann_capacity',['--mode','hann','--config',str(root/'config.json')],{'feature_size':0,'n_fft':2**64-1}),('broadcast_output_capacity',['--mode','log','--input',str(one),'--stride','0','--count',str(2**64-1)],None)]
 cases.append(('extract_frequency_capacity',['--mode','features','--config',str(root/'config.json'),'--input',str(one),'--blas','/workspace/Douyinhehe/.venv/lib/python3.12/site-packages/numpy.libs/libscipy_openblas64_-4b78795a.so'],{'feature_size':2**60,'n_fft':1}))
 for name,args,config in cases:
  if config is not None:(root/'config.json').write_text(json.dumps(config))
  p=subprocess.run([binary]+args+['--output',str(root/'out.f32')],capture_output=True,text=True,timeout=3)
  rows.append({'case':name,'config':config,'status':p.returncode,'stdout':p.stdout,'stderr':p.stderr})
print(json.dumps(rows,indent=2))
