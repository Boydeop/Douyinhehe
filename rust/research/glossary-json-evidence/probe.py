#!/usr/bin/env python3
"""Research only: fresh actual glossary files, unchanged original twice, exact native diagnostics."""
from pathlib import Path
import argparse,hashlib,inspect,json,os,struct,subprocess,sys
p=argparse.ArgumentParser();p.add_argument('--binary',type=Path,required=True);p.add_argument('--output',type=Path,required=True);p.add_argument('--preflight-corpus',action='store_true');p.add_argument('--repo',type=Path,default=Path('/workspace/Douyinhehe'));args=p.parse_args()
repo=args.repo.resolve();base=args.output;base.mkdir(parents=True,exist_ok=True)
for f in ['report.json','observations.jsonl']:(base/f).unlink(missing_ok=True)
os.environ['DOUYINHEHE_HOME']=str(base/'user-data');sys.path.insert(0,str(repo/'src'))
from douyinhehe.glossary import load_glossary
root=base/'user-data/Douyinhehe';folder=root/'glossaries';folder.mkdir(parents=True,exist_ok=True)
cases=[]
def add(family,docs):
 for doc in docs:cases.append({'family':family,'doc':doc})
add('empty',['',' ','\t','\n','\r\n'])
add('object',['{','{ ','{}','{bad}','{true:1}','{null:1}','{1:"x"}',"{'x':'y'}",'{"a"}','{"a":}','{"a":','{"a":"x"','{"a":"x",}','{"a":"x" "b":"y"}','{"a" "x"}','{"a": "x"} trailing','{"a":"x"} {}','{"a":"x",, "b":"y"}','{"a": "x",\r\nbad}','{"a": "x",\r\n}','{"a": "x",\rbad}'])
add('array',['[','[ ','[]','[1','[1 ','[1,','[1,]','[true false]','[}','[1,,2]'])
add('number',['0','-0','01','-01','1.','1e','1e+','--1','+1','.1','1_0','00','0x1','[01]','[1.]','[1e+]','{"n":01}','{"n":1e+}','{"n":1e400}','{"n":-1e400}','{"n":'+('9'*4301)+'}'])
add('constant',['true','tru','trux','True','false','falsx','null','nul','undefined','nil','NaN','Infinity','-Infinity','+Infinity','nan','NAN','{"x":NaN}','{"x":Infinity}','{"x":-Infinity}','{"x":[NaN]}','{"x":{"y":Infinity}}','{"x":NaN,}','{"x":NaNx}','[NaN,]'])
add('string',['"','""','"x','"x\\','"\\q"','"\\v"','"\\u"','"\\u0"','"\\u000"','"\\u00xz"','"x\ny"','"x\t"','"x\x00"','{"x":"a\\q"}','{"x":"a\\uXXXX"}','{"x":"\\ud800"}','{"\\udfff":"y"}','{"x":"\\ud800\\udc00"}','{"x":"\\ud800a"}','{"x":"\\ud800\\u00xx"}','{"x":"\\udc00\\ud800"}','{"😀":"é", bad}','{"😀": "é" "x":"y"}','{"中":"é\\q"}','{"中":"line\nbreak"}'])
add('newlines-bom',['{\r\nbad}','{\rbad}','{\r\n"😀":"é",\r\nbad}','\ufeff{}',' \ufeff{}','{"x":"\ufeff"}','{"x":"\\ufeff"}'])
add('validation',['{" x ":" y "}','{" x ":"first","x":"last"}','{"x":"first","x":"last"}','{"x":{}}','{"x":[]}','{"x":true}','{"x":false}','{"x":null}','{"x":0}','{"x":1.2}','{"x":""}','{"":"x"}','{"x":"a\\nb"}','{"x":"a\\u0000b"}','{"x":"😀中é"}','{"$int":"literal"}','{"x":'+('['*127)+'0'+(']'*127)+'}','{"x":'+('['*128)+'0'+(']'*128)+'}'])
if args.preflight_corpus:
 import itertools
 base_docs=[x['doc'] for x in cases]
 add('preflight-whitespace',[''.join(x) for n in range(7) for x in itertools.product(' \t\n\r',repeat=n)])
 add('preflight-bom',['\ufeff'+doc for doc in base_docs])
 add('preflight-first-key',[a+'{'+b+bad+suffix for a in ['', ' ', '\n', '\t', '\r\n', ' \t\r\n'] for b in ['', ' ', '\n', '\t', '\r\n', ' \t\r\n'] for bad in ['', 'b', '1', "'", '[', '{', 'NaN', '\\', '😀', '\x00', '\ufeff'] for suffix in ['', '}', ' junk']])
 add('preflight-negative-controls',['\u0085','\u00a0','\v','\f','\u2028','\u2029',' \ufeff{}',' \u0085 '])
def typed(v):
 if v is None:return ['None']
 if isinstance(v,bool):return ['bool',v]
 if isinstance(v,int):return ['int',str(v)]
 if isinstance(v,float):return ['float',struct.pack('>d',v).hex()]
 if isinstance(v,str):return ['str',v]
 if isinstance(v,list):return ['list',[typed(x) for x in v]]
 if isinstance(v,dict):return ['dict',[[typed(k),typed(x)] for k,x in v.items()]]
 raise TypeError(type(v))
def outcome(fn,parse=False):
 try:return {'ok':typed(fn())} if parse else {'ok':fn()}
 except Exception as e:
  result={'error':type(e).__name__+': '+str(e)}
  if parse:
   result.update({'kind':type(e).__name__})
   if isinstance(e,json.JSONDecodeError):result.update({'msg':e.msg,'pos':e.pos,'line':e.lineno,'column':e.colno})
  return result
requests=[];observations=[];input_projection=[]
for i,c in enumerate(cases):
 niche=f'Case{i:03}';file=folder/(niche+'.json');file.write_bytes(c['doc'].encode('utf-8'))
 a=outcome(lambda:load_glossary(niche));b=outcome(lambda:load_glossary(niche))
 pa=outcome(lambda:json.loads(file.read_text(encoding='utf-8')),True);pb=outcome(lambda:json.loads(file.read_text(encoding='utf-8')),True)
 if a!=b or pa!=pb:raise RuntimeError(f'unstable original: {i}')
 request={'root':str(root),'niche':niche,'text':c['doc']};requests.append(request)
 observations.append({'index':i,'family':c['family'],'doc':c['doc'],'load':a,'parse':pa})
 input_projection.append({'family':c['family'],'bytes_hex':c['doc'].encode().hex(),'fn':'load_glossary','args':[niche]})
(base/'inputs.jsonl').write_text(''.join(json.dumps(x,ensure_ascii=True)+'\n' for x in input_projection))
run=subprocess.run([str(args.binary)],input=''.join(json.dumps(x,ensure_ascii=True)+'\n' for x in requests),text=True,capture_output=True)
if run.returncode:raise RuntimeError(f'native child exit {run.returncode}: {run.stderr[:500]}')
lines=[x for x in run.stdout.split('\n') if x]
if len(lines)!=len(cases):raise RuntimeError('native output count mismatch')
actual=[json.loads(x) for x in lines]
mismatches=[];families={};ambiguous={}
for obs,n in zip(observations,actual):
 obs['native']=n
 relevant={k:v for k,v in n['load'].items() if k in ['ok','error']}
 obs['matches']=obs['load']==relevant
 obs['candidate_matches']=obs['load']=={k:v for k,v in n['candidate_load'].items() if k in ['ok','error']}
 f=families.setdefault(obs['family'],{'total':0,'match':0,'mismatch':0});f['total']+=1;f['match' if obs['matches'] else 'mismatch']+=1
 if not obs['matches']:mismatches.append(obs['index'])
 if 'error' in n['parse'] and 'error' in obs['parse']:
  key=json.dumps(n['parse'],sort_keys=True)
  ambiguous.setdefault(key,[]).append(obs)
ambiguities=[]
for key,group in ambiguous.items():
 expected={x['parse']['error'] for x in group}
 if len(expected)>1:ambiguities.append({'native':json.loads(key),'originals':[{'index':x['index'],'doc':x['doc'],'parse':x['parse']} for x in group]})
candidate_failed=[o['index'] for o in observations if not o['candidate_matches']]
report={'candidate':{'total':len(cases),'matched':len(cases)-len(candidate_failed),'mismatched':len(candidate_failed),'mismatch_indices':candidate_failed},'schema':'glossary-json-research@1','total':len(cases),'matched':len(cases)-len(mismatches),'mismatched':len(mismatches),'mismatch_indices':mismatches,'python':sys.version,'integer_digit_limit':sys.get_int_max_str_digits(),'original_twice_stable':True,'preflight_intercepts':sum('kind' not in a['candidate_load'] and 'error' in a['candidate_load'] for a in actual),'families':families,'same_native_error_different_original':ambiguities,'source_hashes':{'original':hashlib.sha256((repo/'src/douyinhehe/glossary.py').read_bytes()).hexdigest(),'domain_glossary':hashlib.sha256((repo/'rust/domain/src/glossary.rs').read_bytes()).hexdigest(),'json_decoder':hashlib.sha256(Path(inspect.getfile(json.decoder)).read_bytes()).hexdigest(),'driver':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'binary':hashlib.sha256(args.binary.read_bytes()).hexdigest()}}
(base/'observations.jsonl').write_text(''.join(json.dumps(x,ensure_ascii=True)+'\n' for x in observations))
(base/'report.json').write_text(json.dumps(report,ensure_ascii=True,indent=2)+'\n')
print(json.dumps({'total':report['total'],'matched':report['matched'],'mismatched':report['mismatched'],'ambiguous_error_groups':len(ambiguities)}))

# This corpus is an exact equality check: recorded native differences remain a failure.
if mismatches:sys.exit(1)
