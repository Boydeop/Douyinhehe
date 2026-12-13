import json,tempfile,subprocess,sys
from pathlib import Path
import numpy as np
from faster_whisper.feature_extractor import FeatureExtractor
rows=[]
with tempfile.TemporaryDirectory(prefix='asr-math-nan-review-') as td:
 root=Path(td)
 for name,value in [('nan',np.nan),('posinf',np.inf),('neginf',-np.inf)]:
  audio=np.array([value],dtype=np.float32);audio.tofile(root/'audio.f32')
  with np.errstate(all='ignore'):original=FeatureExtractor()(audio)
  p=subprocess.run(['/workspace/scratch/rust-anything-media-target/release/math_oracle','--mode','features','--input',str(root/'audio.f32'),'--blas','/workspace/Douyinhehe/.venv/lib/python3.12/site-packages/numpy.libs/libscipy_openblas64_-4b78795a.so','--output',str(root/'native.f32')],capture_output=True,text=True,timeout=10)
  native=np.fromfile(root/'native.f32',dtype=np.float32)
  rows.append({'input':name,'status':p.returncode,'original_shape':original.shape,'original_nan_count':int(np.isnan(original).sum()),'original_values':np.unique(original).astype(str).tolist(),'native_nan_count':int(np.isnan(native).sum()),'native_values':np.unique(native).astype(str).tolist(),'bit_mismatches':int(np.count_nonzero(original.reshape(-1).view(np.uint32)!=native.view(np.uint32))),'original_bits':[hex(int(x)) for x in np.unique(original.view(np.uint32))],'native_bits':[hex(int(x)) for x in np.unique(native.view(np.uint32))],'native_metadata':json.loads(p.stdout)})
print(json.dumps(rows,indent=2))
