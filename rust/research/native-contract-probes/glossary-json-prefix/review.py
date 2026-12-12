"""Independent bounded prefix-only review, original json.loads twice."""
import hashlib,itertools,json,pathlib,subprocess
S=pathlib.Path('/workspace/Douyinhehe/rust/research/glossary-json-evidence/scoped-proposal.rs.txt');E=pathlib.Path('/workspace/scratch/glossary-json-research/src/preflight.rs');assert S.read_bytes()==E.read_bytes()
inputs=[]
for ws in ['', ' ', '\n\t', '\r', '\r\n\r', '\t\n '*7]:
 for suffix in ['', 'NaN', 'Infinity', '-Infinity', 'undefined', '\ufeff', '\u00a0', '\x00', '\v', '\f', '😀', ']', ':', ',', '/*x*/', "'x'", '{', '"', '}', '"x":NaN}', '"x":"\\ud800"}', '"\\udfff":"y"}', '"x":Infinity}', '"x":-Infinity}', '"x":"\\ud83d\\ude00"}', '}garbage']:
  inputs.append(ws+'{'+ws+suffix)
 inputs += [ws,'\ufeff'+ws+'NaN',ws+'\ufeff{}',ws+'NaN',ws+'Infinity',ws+'-Infinity']
inputs+=['{"x":"\\ud800"}','{"\\udfff":"y"}','{"x":NaN}','{"x":Infinity}','{"x":-Infinity}','{"x":"\\ud83d\\ude00"}','{}','{"x":"y"}','[NaN]','"\\ud800"','\u00a0','\u0085','\u2028','\v','\f']
# Match actual file boundary's universal-newline input into prefix classifier.
inputs=[x.replace('\r\n','\n').replace('\r','\n') for x in inputs]
def original(text):
 try:json.loads(text);return '<success>'
 except Exception as e:return type(e).__name__+': '+str(e)
run=subprocess.run(['/tmp/glossary-json-prefix'],input=''.join(x.encode().hex()+'\n' for x in inputs),text=True,capture_output=True,check=True)
actual=run.stdout.split('\n')[:-1];assert len(actual)==len(inputs);rows=[]
for text,a in zip(inputs,actual):
 want=original(text);assert want==original(text)
 assert a=='<delegate>' or a==want,(repr(text),a,want)
 if want=='<success>':assert a=='<delegate>'
 rows.append({'text':text,'original':want,'candidate_prefix':a,'matches_when_intercepted':a=='<delegate>' or a==want})
report={'status':'PASS','cases':len(rows),'intercepted':sum(x['candidate_prefix']!='<delegate>' for x in rows),'successful_originals_delegated':sum(x['original']=='<success>' for x in rows),'source_sha256':hashlib.sha256(S.read_bytes()).hexdigest(),'binary_sha256':hashlib.sha256(pathlib.Path('/tmp/glossary-json-prefix').read_bytes()).hexdigest(),'observations':rows}
pathlib.Path(__file__).with_name('review.json').write_text(json.dumps(report,ensure_ascii=True,indent=2)+'\n');print({k:v for k,v in report.items() if k!='observations'})
