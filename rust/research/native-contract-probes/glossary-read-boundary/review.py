"""Independent small file-boundary probes; no production source edits."""
from pathlib import Path
import hashlib,itertools,json,subprocess,tempfile
B=Path('/workspace/scratch/rust-target/debug/glossary-read-boundary')
S=Path('/workspace/scratch/glossary-read-boundary');requests=[];expected=[];labels=[]
def outcome(call):
 try:return {'ok':call()}
 except Exception as e:return {'error':type(e).__name__+': '+str(e)}
def add(label,req,fn):
 a=outcome(fn);assert a==outcome(fn);labels.append(label);requests.append(req);expected.append(a)
with tempfile.TemporaryDirectory(prefix='glossary-peer-',dir='/tmp') as tmp:
 root=Path(tmp)
 # Actual read_text files include positions beyond usual IO buffers and bytes
 # after CR/CRLF; decoder positions must precede newline translation.
 for offset in [0,1,8191,8192,65535]:
  for seq in [b'\xe0\x9f',b'\xed\xa0',b'\xf0\x8f',b'\xf4\x90',b'\xf0\x90\x80',b'\xe2\x82x',b'\xf0\x90\x80x',b'\xff']:
   data=(b'a\r\n'*(offset//3)+b'a'*(offset%3))+seq
   p=root/'bytes.txt';p.write_bytes(data)
   # Unique file avoids request-time state changing later.
   p=root/f'{len(requests)}.txt';p.write_bytes(data)
   add(f'offset{offset}-{seq.hex()}',{'op':'read','path':str(p)},lambda p=p:p.read_text(encoding='utf-8'))
 for pieces in itertools.product(['\r','\n','\r\n'],repeat=4):
  p=root/f'{len(requests)}.txt';p.write_bytes(('中'+''.join(pieces)+'\u0085\u2028\u2029😀').encode())
  add('universal-'+repr(pieces),{'op':'read','path':str(p)},lambda p=p:p.read_text(encoding='utf-8'))
 for name in ["single'",'double"',"both'\"",'tab\treturn\rline\n','private\ue000','line\u2028format\u200b','emoji😀']:
  p=root/name;p.mkdir();add('directory-'+repr(name),{'op':'read','path':str(p)},lambda p=p:p.read_text(encoding='utf-8'))
 run=subprocess.run([str(B)],input=''.join(json.dumps(r)+'\n' for r in requests),text=True,capture_output=True,check=True)
 actual=[json.loads(x) for x in run.stdout.split('\n') if x];assert len(actual)==len(expected)
 rows=[{'label':label,'request':req,'expected':e,'actual':a,'matches':e==a} for label,req,e,a in zip(labels,requests,expected,actual)]
report={'status':'PASS' if all(x['matches'] for x in rows) else 'FAIL','cases':len(rows),'mismatches':sum(not x['matches'] for x in rows),'binary_sha256':hashlib.sha256(B.read_bytes()).hexdigest(),'proposed_patch_sha256':hashlib.sha256((S/'proposed-domain.patch').read_bytes()).hexdigest(),'helper_sha256':hashlib.sha256((S/'src/lib.rs').read_bytes()).hexdigest(),'scope':'Linux strict UTF8 real-file byte offsets/newlines/directory errors; Python original file boundary evaluated twice. Windows runtime and JSON diagnostics unverified.','observations':rows}
out=Path(__file__).with_name('review.json');out.write_text(json.dumps(report,ensure_ascii=True,indent=2)+'\n');print(report['status'],report['cases'],report['mismatches']);assert not report['mismatches']
