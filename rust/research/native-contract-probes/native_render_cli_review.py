import subprocess,tempfile,os,pathlib,json
native='/workspace/scratch/rust-target/debug/douyinhehepro'
python='/workspace/Douyinhehe/.venv/bin/python'
root='/workspace/Douyinhehe'
with tempfile.TemporaryDirectory() as td:
 d=pathlib.Path(td); ff=d/'ffmpeg';ff.write_text('#!/bin/sh\nprintf invoked > "'+str(d/'invoked')+'"\nexit 7\n');ff.chmod(0o755)
 env=os.environ|{'PATH':td,'PYTHONPATH':root+'/src','HOME':td,'LOCALAPPDATA':td,'XDG_DATA_HOME':td}
 for command in [[python,'-m','douyinhehe','--render-self-test'],[native,'--render-self-test']]:
  (d/'invoked').unlink(missing_ok=True)
  r=subprocess.run(command,cwd=root,env=env,capture_output=True,text=True)
  print(json.dumps({'command':command,'status':r.returncode,'stderr':r.stderr,'ffmpeg_invoked':(d/'invoked').exists()}))
