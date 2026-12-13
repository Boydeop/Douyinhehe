import runpy,subprocess,json,tempfile,os,itertools,random
from pathlib import Path
original=runpy.run_path('/workspace/Douyinhehe/scripts/f2_worker.py')['validate_source_url']
binary='/workspace/scratch/rust-target/debug/DouyinF2Worker'
hosts=['[]','[::]','[::1]','[::1%eth0]','[::1%]','[::1%x%y]','[127.0.0.1]','[001.1.1.1]','[v1.x]','[vF.A:B]','[V1.x]','[v.x]','[v1.]','[::ffff:192.168.1.1]','[::ffff:192.168.001.1]','[::gg]','[1:2:3:4:5:6:7:8]','[1:2:3:4:5:6:7:8:9]','[::1]suffix','prefix[::1]','[[::1]]','[v1.foo[bar]','douyin.com','douyin.com:','douyin.com:0','douyin.com:\u200b','douyin.com\uff0fexample','douyin.com\uff1a443','douyin.com\uff20example']
urls=[scheme+'//'+userinfo+host+'/user/a' for scheme,userinfo,host in itertools.product(['https:','http:','', '1https:'],['', 'user@', ':@'],hosts)]
random.Random(73).shuffle(urls)
results=[];mismatches=[]
with tempfile.TemporaryDirectory(prefix='f2-bracket-review-') as td:
 for url in urls:
  for mode in ['one','post']:
   try:original(url,mode);want=None
   except Exception as e:want=str(e)
   p=subprocess.run([binary,'--url',url,'--mode',mode,'--path',td+'/session','--result-file',td+'/result.json'],env=os.environ|{'DOUYINHEHE_F2_ENGINE':'/bin/true'},text=True,capture_output=True)
   got=None if p.returncode==0 else p.stderr.split('\n')[0].removeprefix('error: ')
   if want!=got:mismatches.append({'url':url,'mode':mode,'original':want,'native':got})
   results.append(want==got)
print(json.dumps({'probes':len(results),'matched':sum(results),'differences':mismatches},ensure_ascii=False,indent=2))
