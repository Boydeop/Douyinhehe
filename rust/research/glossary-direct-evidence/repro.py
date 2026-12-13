from pathlib import Path
import os,sys,json,hashlib,subprocess,importlib.util
base=Path('/workspace/scratch/glossary-direct-experiment')
repo=Path('/workspace/Douyinhehe')
os.environ['DOUYINHEHE_HOME']=str(base/'user-data')
sys.path.insert(0,str(repo/'src'))
from douyinhehe import glossary as original
sys.path.insert(0,str(base/'bridge/python'))
import glossary_direct_rs as native
spec=importlib.util.spec_from_file_location('prepare_fixture',base/'prepare.py')
prep=importlib.util.module_from_spec(spec)
# Importing prepare.py would overwrite its input-only corpus; reuse only reset via CLI.
def reset():subprocess.run([sys.executable,str(base/'prepare.py'),'reset'],check=True,stdout=subprocess.DEVNULL)
def result(fn,*args):
 try:
  v=fn(*args)
  return {'ok':v if isinstance(v,(dict,list,str,int,float,bool,type(None))) else str(v),'type':type(v).__name__}
 except Exception as e:return {'error':type(e).__name__+': '+str(e),'module':type(e).__module__}
report={'schema':'glossary-direct-repro@1','original_sha256':hashlib.sha256((repo/'src/douyinhehe/glossary.py').read_bytes()).hexdigest(),'native_glossary_sha256':hashlib.sha256((repo/'rust/domain/src/glossary.rs').read_bytes()).hexdigest(),'cases':[]}
for niche in ['Invalid JSON','Directory','Bad UTF8']:
 row={'niche':niche}
 for name,module in [('original',original),('native',native)]:
  samples=[]
  for _ in range(2):reset();samples.append(result(module.load_glossary,niche))
  row[name]=samples
  row[name+'_stable']=samples[0]==samples[1]
 report['cases'].append(row)
report['persistence']=[]
for name,module in [('original',original),('native',native)]:
 reset();saved=result(module.save_glossary,'ByteProof',{' 收纳 ':' lưu trữ ','折叠':'gấp'})
 file=base/'user-data/Douyinhehe/glossaries/ByteProof.json'
 data=file.read_bytes()
 report['persistence'].append({'engine':name,'save':saved,'load':result(module.load_glossary,'ByteProof'),'bytes_hex':data.hex(),'sha256':hashlib.sha256(data).hexdigest(),'temp_files':[p.name for p in file.parent.iterdir() if p.suffix=='.tmp']})
report['equal_saved_bytes']=report['persistence'][0]['bytes_hex']==report['persistence'][1]['bytes_hex']
(base/'production-repro.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
print(json.dumps({'exact_production_error_mismatches':len(report['cases']),'equal_saved_bytes':report['equal_saved_bytes']}))
