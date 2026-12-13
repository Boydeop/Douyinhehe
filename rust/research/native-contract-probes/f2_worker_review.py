"""Fresh F2 protocol review with unchanged original and isolated fake upstream."""
import contextlib,io,json,os,runpy,subprocess,sys,tempfile,types
from pathlib import Path
ROOT=Path('/workspace/Douyinhehe')
NATIVE=Path('/workspace/scratch/rust-target/debug/DouyinF2Worker')
ORIGINAL=runpy.run_path(str(ROOT/'scripts/f2_worker.py'))
PROVIDER='''#!/workspace/Douyinhehe/.venv/bin/python
import json,sys,os
from pathlib import Path
a=sys.argv[1:]
if a==['dy','--help']:raise SystemExit(0)
root=Path(a[a.index('--path')+1]);root.mkdir(parents=True,exist_ok=True)
(root/'频道').mkdir(exist_ok=True)
for name,n in [('视频.mp4',1024),('频道/第二😀.mp4',2048),('tiny.mp4',1023),('UPPER.MP4',1024),('audio.mp3',1024)]:
 (root/name).write_bytes(b'x'*n)
(root/'internal.mp4').symlink_to(root/'视频.mp4')
out=root.parent/'outside.mp4';out.write_bytes(b'z'*2048)
(root/'external.mp4').symlink_to(out)
(root/'directory-link').symlink_to(root.parent,target_is_directory=True)
Path(os.environ['REVIEW_LOG']).write_text(json.dumps(a))
print('review fake provider')
raise SystemExit(int(os.environ.get('REVIEW_EXIT','0')))
'''
def original(args,provider,env):
 f2=types.ModuleType('f2');f2.__version__='review'
 cli=types.ModuleType('f2.cli.cli_commands')
 class Main:
  @staticmethod
  def main(args,standalone_mode=False):
   p=subprocess.run([str(provider)]+args,env=env,capture_output=True,text=True)
   print(p.stdout,end='')
   if p.returncode:raise RuntimeError('upstream failed')
 cli.main=Main()
 sys.modules.update({'f2':f2,'f2.cli':types.ModuleType('f2.cli'),'f2.cli.cli_commands':cli})
 old=sys.argv;sys.argv=['f2_worker.py']+args
 output=io.StringIO();err=io.StringIO()
 try:
  with contextlib.redirect_stdout(output),contextlib.redirect_stderr(err):
   try:status=ORIGINAL['main']()
   except SystemExit as e:status=e.code
   except Exception:status=1
 finally:sys.argv=old
 return status,output.getvalue(),err.getvalue()
results=[]
with tempfile.TemporaryDirectory(prefix='f2-independent-review-') as td:
 root=Path(td);provider=root/'provider';provider.write_text(PROVIDER);provider.chmod(0o755)
 for mode,count in [('one','0'),('one','50'),('post','0'),('post','5_0'),('post','٠٥')]:
  outcomes=[]
  for label in ['original','native']:
   folder=root/(mode+'-'+count+'-'+label);manifest=root/(folder.name+'.json');log=root/(folder.name+'.log')
   env=os.environ|{'DOUYINHEHE_F2_ENGINE':str(provider),'REVIEW_LOG':str(log)}
   args=['--mode',mode,'--max-counts',count,'--url','https://www.douyin.com/user/review','--path',str(folder),'--result-file',str(manifest)]
   if label=='original':status,stdout,stderr=original(args,provider,env)
   else:
    p=subprocess.run([str(NATIVE)]+args,env=env,capture_output=True,text=True);status,stdout,stderr=p.returncode,p.stdout,p.stderr
   argv=json.loads(log.read_text());argv[6]='<session>'
   outcomes.append({'status':status,'stdout':stdout,'manifest':manifest.read_text(),'args':argv})
  assert outcomes[0]==outcomes[1],outcomes
  results.append({'mode':mode,'count':count,'matched':True,'provider_args':outcomes[0]['args'],'manifest':outcomes[0]['manifest']})
 # Request validation must not invoke provider or create the requested output folder.
 for url,mode in [('http://douyin.com/user/x','post'),('https://name@douyin.com/user/x','post'),('https://evil.test/user/x','one'),('https://douyin.com/video/1','post')]:
  folder=root/'must-not-create';manifest=root/'not-created.json';log=root/'not-invoked.log';env=os.environ|{'DOUYINHEHE_F2_ENGINE':str(provider),'REVIEW_LOG':str(log)}
  args=['--mode',mode,'--url',url,'--path',str(folder),'--result-file',str(manifest)]
  a=original(args,provider,env);b=subprocess.run([str(NATIVE)]+args,env=env,capture_output=True,text=True)
  assert a[0]==b.returncode==2
  assert not folder.exists() and not manifest.exists() and not log.exists()
  results.append({'url':url,'mode':mode,'rejected_before_provider':True})
print(json.dumps({'matched':len(results),'results':results},ensure_ascii=False,indent=2))
