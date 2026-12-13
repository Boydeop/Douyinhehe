import sys,subprocess,json,random
sys.path[:0]=['src','rust/reference']
from domain_oracle import domain
p=subprocess.Popen(['/workspace/scratch/rust-domain-target/debug/examples/oracle'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
def case(action,value):
 x={'action':action,'value':value};p.stdin.write(json.dumps(x)+'\n');p.stdin.flush();actual=json.loads(p.stdout.readline())
 try: expected={'ok':domain(action,value)}
 except Exception as e: expected={'error':{'kind':type(e).__name__,'message':str(e)}}
 # decimal class Rust kind normalization
 if 'error' in actual: actual['error']['kind']=actual['error']['kind'].split('.')[-1]
 if actual!=expected: print(json.dumps({'input':x,'expected':expected,'actual':actual},ensure_ascii=False));return False
 return True
header='campaign,video_id,platform,views,clicks,orders,commission\n'
for s in ['0','-0','-0.0001','0E-999999','1e-1000027','1e-1000026','1e-999999','1e-1000000','1e-10000000','+_1','1_','._1','1e_2','1e+_2']:
 case('report',{'text':header+'c,v,p,1,1,1,'+s+'\n','limit':10})
for s in ['1\n00:00:00,000 --> 00:00:01,000\nx\r', '1\r00:00:00,000 --> 00:00:01,000\rx\r','1\r\n00:00:00,000 --> 00:00:01,000\r\nx\r']:
 case('trim',{'text':s,'start':0,'end':None})
for row in ['"c"x,v,p,1,1,1,1','c,v,p,1,1,1,"1"x','c,v,p,1,1,1,"1\r2"','c,v,p,1,1,1,1\r\rc,v,p,1,1,1,1','c,v,p,1,1,1,1\n,', 'c,v,p,1,1,1,1\n\x00']:
 case('report',{'text':header+row,'limit':10})
for prefix in ['\ufeff','\ufeff\ufeff','\ufeff\ufeff\ufeff','\x00','\n','\r','\r\n']:
 case('report',{'text':prefix+header+'c,v,p,1,1,1,1\n','limit':10})
for s in ['1e9223372036854775807','1e-9223372036854775808','0e9223372036854775807','0e-9223372036854775808','1e9999999999999999999999999999999999999', '0E-9999999999999999999999999999999999999']:
 case('report',{'text':header+'c,v,p,1,1,1,'+s+'\n','limit':10})
for s in ['\u200b','\xa0x\xa0','\u2028x\u2028','\x00','\u0378','\ue000','\U000e0001','x\x85']:
 case('report',{'text':header+'c,v,p,'+s+',1,1,1\n','limit':10})
