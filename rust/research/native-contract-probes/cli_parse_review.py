import subprocess,os,json
r='/workspace/Douyinhehe';py=r+'/.venv/bin/python';native='/workspace/scratch/rust-target/debug/douyinhehepro'
for args in [['-h','--s'],['--help','--s'],['--help','--s=x'],['--help','--version=x'],['--version=x','--help'],['--help','--unknown'],['--help','--=x'],['-h','--o=x'],['--help','--ui=x']]:
 a=subprocess.run([py,'-m','douyinhehe']+args,env=os.environ|{'PYTHONPATH':r+'/src'},capture_output=True,text=True)
 b=subprocess.run([native]+args,capture_output=True,text=True)
 if (a.returncode,a.stdout,a.stderr)!=(b.returncode,b.stdout,b.stderr):print(json.dumps({'args':args,'original':[a.returncode,a.stdout,a.stderr],'native':[b.returncode,b.stdout,b.stderr]}))
