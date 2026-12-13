import subprocess,json,sys
sys.path[:0]=['src','rust/reference'];from domain_oracle import domain
header='campaign,video_id,platform,views,clicks,orders,commission\n'
for s in ['1e-9223372036854775807','1e-9223372036854775806','1e-9223372036854775781','1e9223372036854775806','1e999999999999999999','0e-9223372036854775807']:
 x={'action':'report','value':{'text':header+'c,v,p,1,1,1,'+s+'\n','limit':10}}
 try:
  a=domain(x['action'],x['value'])
 except Exception as e:a=type(e).__name__+':'+str(e)
 try:
  p=subprocess.run(['/workspace/scratch/rust-domain-target/debug/examples/oracle'],input=json.dumps(x)+'\n',text=True,capture_output=True,timeout=3);b=[p.returncode,p.stdout,p.stderr]
 except subprocess.TimeoutExpired:b='TIMEOUT'
 print(s,a,b)
