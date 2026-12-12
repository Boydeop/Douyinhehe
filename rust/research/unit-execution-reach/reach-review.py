"""Review-only observed original execution; never writes registry/bindings."""
import gzip,ast,concurrent.futures,dis,hashlib,importlib.util,json,os,pathlib,shutil,struct,subprocess,sys,tempfile,threading,time
ROOT=pathlib.Path('/workspace/Douyinhehe').resolve()
LEDGER=pathlib.Path('/workspace/scratch/registry-ledger-current.json')
BACKUP=pathlib.Path('/workspace/scratch/bridge-ownership-backup-20261212T155815Z')
CRATES=['affiliate-metrics-rs','domain-rs','storage-identity-rs','storage-project-rs','media-contract-rs','integrations-contract-rs','runtime-redact-rs']
MIGRATING={'domain-rs','storage-identity-rs','storage-project-rs','integrations-contract-rs'}
CONTEXT={
 'affiliate-metrics-rs':'Original Metrics dataclass/as_dict only.',
 'domain-rs':'Original value methods, temporary CSV/SRT file helpers, no remote/model inference.',
 'storage-identity-rs':'Stdlib json.dumps/SHA256 adapter; no original business call is inferred.',
 'storage-project-rs':'Original ClipEditState.from_mapping and project state serialization; no project-file/asset verification inferred.',
 'media-contract-rs':'Original geometry/layout/font/command/mask/URL value helpers; no real render/inference inferred.',
 'integrations-contract-rs':'Original URL/receipt/Qt form/Gemini/submission orchestration with fake Client/Store/cache boundaries; no real HTTP/Store SQL inferred.',
 'runtime-redact-rs':'Original text redaction only; no event/log-file operations inferred.'}
def digest(data):return hashlib.sha256(data).hexdigest()
def readjson(p):return json.loads(pathlib.Path(p).read_text())
def save(p,v):pathlib.Path(p).write_text(json.dumps(v,ensure_ascii=True,indent=2))
def business(filename):
 try:
  p=pathlib.Path(filename)
  # Most interpreter/stdlib calls take this fast path; generated dataclass
  # <string> code never turns into an inferred business source location.
  if not str(p).startswith((str(ROOT/'src')+os.sep,str(ROOT/'scripts')+os.sep)):return None
  p=p.resolve();rel=p.relative_to(ROOT).as_posix()
  return rel if rel.startswith(('src/','scripts/')) and p.suffix=='.py' else None
 except (ValueError,OSError):return None
class Defs(ast.NodeVisitor):
 def __init__(self):self.prefix='';self.functions={};self.raises=set()
 def visit_ClassDef(self,node):
  old=self.prefix;self.prefix=f'{old}.{node.name}' if old else node.name
  for child in node.body:self.visit(child)
  self.prefix=old
 def fn(self,node):
  name=f'{self.prefix}.{node.name}' if self.prefix else node.name
  self.functions[name]={'line':node.lineno,'decorators':[x.lineno for x in node.decorator_list]}
  old=self.prefix;self.prefix=name+'.<locals>'
  for child in node.body:self.visit(child)
  self.prefix=old
 visit_FunctionDef=fn;visit_AsyncFunctionDef=fn
 def visit_Raise(self,node):self.raises.add(node.lineno)
def encoded_fingerprint(value,driver):
 # Decode using the exact preserved driver, then preserve Python types, float
 # bits, dict ordering, Unicode code points and sequence/set identities.
 def fp(v):
  if v is None:return ['none']
  if isinstance(v,bool):return ['bool',v]
  if isinstance(v,int):return ['int',str(v)]
  if isinstance(v,float):return ['float',struct.pack('>d',v).hex()]
  if isinstance(v,str):return ['str',[ord(c) for c in v]]
  if isinstance(v,bytes):return ['bytes',v.hex()]
  if isinstance(v,pathlib.Path):return ['path',type(v).__name__,str(v)]
  if isinstance(v,list):return ['list',[fp(x) for x in v]]
  if isinstance(v,tuple):return ['tuple',[fp(x) for x in v]]
  if isinstance(v,dict):return ['dict',[[fp(k),fp(x)] for k,x in v.items()]]
  if isinstance(v,(set,frozenset)):return [type(v).__name__,sorted([fp(x) for x in v],key=lambda x:json.dumps(x,sort_keys=True))]
  # Standard/dataclass markers not decoded by this driver remain dictionaries.
  if hasattr(v,'__dict__'):return ['object',type(v).__module__,type(v).__qualname__,fp(vars(v))]
  raise TypeError(f'Unreviewed decoded fingerprint type {type(v)}')
 return fp(driver['dec'](value))
def worker(spec_path,out_path):
 spec=readjson(spec_path);crate=spec['crate'];ledger=readjson(LEDGER)
 dspec=importlib.util.spec_from_file_location('preserved_review_driver',spec['driver'])
 module=importlib.util.module_from_spec(dspec);dspec.loader.exec_module(module);driver=vars(module)
 driver['pin_clock']()
 defs={};sources={};exports={};raises={};unusable=[]
 for obligation in ledger['obligations']:
  if obligation['family'] not in ('export','error-path'):continue
  file,number=obligation['site'].rsplit(':',1);number=int(number)
  if not file.startswith(('src/','scripts/')) or not file.endswith('.py'):continue
  if file not in defs:
   raw=(ROOT/file).read_bytes();sources[file]={'sha256':digest(raw),'line_sha256':{}}
   tree=Defs();tree.visit(ast.parse(raw,filename=str(ROOT/file)));defs[file]=tree
  sources[file]['line_sha256'][str(number)]=digest((ROOT/file).read_bytes().split(b'\n')[number-1])
  if obligation['family']=='export':
   definition=defs[file].functions.get(obligation['name'])
   if definition and number in [definition['line']]+definition['decorators']:
    exports.setdefault((file,obligation['name']),[]).append(obligation)
  elif number in defs[file].raises:
   raises.setdefault((file,number,obligation['name']),[]).append(obligation)
  else:unusable.append({'id':obligation['id'],'reason':'ledger site is not a current Python AST raise start'})
 # Hash/AST snapshot precedes original imports, which remain outside tracing.
 modules={name:driver['load'](path) for name,path in spec['modules'].items()}
 active=[None];main_ident=threading.get_ident();thread_origins={};case_events={};offsets={};path_cache={};suppressed=[0]
 def rel(frame):
  name=frame.f_code.co_filename
  if name not in path_cache:path_cache[name]=business(name)
  return path_cache[name]
 def case_for_thread():
  current=active[0]
  if current is None:return None
  ident=threading.get_ident()
  if ident==main_ident:return current
  key=(ident,id(threading.current_thread()))
  origin=thread_origins.setdefault(key,current)
  # Do not attribute a late background continuation to a following case.
  return current if origin==current else None
 def importing(frame):
  parent=frame
  while parent:
   if parent.f_code.co_name=='<module>' and rel(parent) is not None:return True
   parent=parent.f_back
  return False
 def add(obligation,detail):
  case_events.setdefault(obligation['id'],{'obligation':obligation,'detail':detail})
 def profile(frame,event,arg):
  if event!='call' or case_for_thread() is None:return
  file=rel(frame)
  if file is None:return
  if importing(frame):suppressed[0]+=1;return
  for obligation in exports.get((file,frame.f_code.co_qualname),[]):
   add(obligation,{'event':'Python call','qualname':frame.f_code.co_qualname,'code_first_line':frame.f_code.co_firstlineno})
 def trace(frame,event,arg):
  file=rel(frame)
  if file is None:return None
  if event=='exception' and case_for_thread() is not None:
   if importing(frame):return trace
   code=frame.f_code
   if code not in offsets:offsets[code]={x.offset:x for x in dis.get_instructions(code)}
   instruction=offsets[code].get(frame.f_lasti)
   # CALL/load errors and propagation events are never treated as raise-site hits.
   if instruction is not None and instruction.opname=='RAISE_VARARGS':
    at=instruction.positions.lineno or frame.f_lineno
    for obligation in raises.get((file,at,code.co_qualname),[]):
     kind,value,_=arg;text=str(value)
     add(obligation,{'event':'exception at actual RAISE_VARARGS','qualname':code.co_qualname,'opcode':instruction.opname,'offset':instruction.offset,'exception_type':kind.__module__+'.'+kind.__qualname__,'message_prefix':text[:300],'message_chars':len(text),'message_sha256':digest(text.encode('utf8','surrogatepass'))})
  return trace
 hits={};failures=[];checks=[];replays=[];validated=0
 sys.setprofile(profile);sys.settrace(trace);threading.setprofile(profile);threading.settrace(trace)
 try:
  for record in spec['cases']:
   line=record['line'];expected=record['value'];case_events.clear()
   if driver.get('PIN_CASE'):driver['PIN_CASE'](line-1)
   active[0]=line
   try:result=driver['run_case'](modules[expected.get('class') or expected['fn']],expected)
   finally:active[0]=None
   observed={k:expected[k] for k in ('fn','class','ctor','calls','args','kwargs') if k in expected}
   fx=result.pop('fx',None);result.pop('before',None);result.pop('now',None);observed.update(result)
   if fx is not None:observed['post']=True;observed.update(fx)
   try:
    want_fp=encoded_fingerprint(expected,driver);actual_fp=encoded_fingerprint(observed,driver)
    same=want_fp==actual_fp
   except Exception as error:
    same=False;want_fp=actual_fp=None;failures.append({'reference':f'unit:rust/{crate}:{line}','comparison_error':type(error).__name__+': '+str(error)})
   check={'reference':f'unit:rust/{crate}:{line}','case_sha256':record['sha256'],'matched':same,'actual_record_sha256':digest(json.dumps(observed,ensure_ascii=True,separators=(',',':')).encode())}
   check['expected_typed_fingerprint_sha256']=digest(json.dumps(want_fp,ensure_ascii=True,separators=(',',':')).encode())
   check['actual_typed_fingerprint_sha256']=digest(json.dumps(actual_fp,ensure_ascii=True,separators=(',',':')).encode())
   check['trace_first_event_per_id']=[{'id':oid,'site':e['obligation']['site'],'source_sha256':sources[e['obligation']['site'].rsplit(':',1)[0]]['sha256'],'source_line_sha256':sources[e['obligation']['site'].rsplit(':',1)[0]]['line_sha256'][e['obligation']['site'].rsplit(':',1)[1]],'reason':e['detail']} for oid,e in sorted(case_events.items())]
   replays.append({'reference':check['reference'],'case_sha256':record['sha256'],'observed_original':observed,'comparison':check})
   checks.append(check)
   if not same:
    failures.append({'reference':check['reference'],'case_sha256':record['sha256'],'expected':expected,'observed':observed,'observed_target_ids_discarded':list(case_events)})
    continue
   validated+=1
   for oid,event in case_events.items():
    obligation=event['obligation'];file,number=obligation['site'].rsplit(':',1)
    item=hits.setdefault(oid,{'id':oid,'family':obligation['family'],'site':obligation['site'],'name':obligation['name'],'source_sha256':sources[file]['sha256'],'source_line_sha256':sources[file]['line_sha256'][number],'matched_case_count':0,'witnesses':[]})
    item['matched_case_count']+=1
    if len(item['witnesses'])<4:item['witnesses'].append({'reference':check['reference'],'case_sha256':record['sha256'],'driver_sha256':spec['driver_sha256'],'original_module':spec['modules'][expected.get('class') or expected['fn']],'original_module_sha256':spec['module_hashes'][expected.get('class') or expected['fn']],'output_and_poststate_match':True,'reason':event['detail']})
   if line%200==0:print(json.dumps({'crate':crate,'verified':validated,'at_line':line}),flush=True)
 finally:
  active[0]=None;sys.setprofile(None);sys.settrace(None);threading.setprofile(None);threading.settrace(None)
 changed=[file for file,item in sources.items() if digest((ROOT/file).read_bytes())!=item['sha256']]
 module_changed=[name for name,path in spec['modules'].items() if digest(pathlib.Path(path).read_bytes())!=spec['module_hashes'][name]]
 if changed or module_changed:
  failures.append({'changed_sources':changed,'changed_original_modules':module_changed});hits={}
 replay_path=pathlib.Path(out_path).with_name('original-replays.jsonl.gz')
 replay_raw=b''.join((json.dumps(r,ensure_ascii=True,separators=(',',':'))+'\n').encode() for r in replays)
 replay_path.write_bytes(gzip.compress(replay_raw,mtime=0))
 save(out_path,{'replay_sha256':digest(replay_path.read_bytes()),'replay_uncompressed_sha256':digest(replay_raw),'crate':crate,'case_count':len(spec['cases']),'validated_count':validated,'driver_sha256':spec['driver_sha256'],'cases_file_sha256':spec['cases_file_sha256'],'sources_changed':changed,'context':CONTEXT[crate],'scratch_cwd':str(pathlib.Path.cwd()),'pin':spec['pin'],'import_call_events_suppressed':suppressed[0],'hits':list(hits.values()),'checks':checks,'failures':failures,'unusable_raise_sites':unusable})
 print(json.dumps({'crate':crate,'finished':True,'validated':validated,'cases':len(spec['cases']),'candidate_ids':len(hits),'mismatches':len(failures)}),flush=True)
def snapshot(out):
 out.mkdir(parents=True,exist_ok=True);backup=readjson(BACKUP/'backup-manifest.json');old={x['crate']:x for x in backup['crates']};specs=[]
 for crate in CRATES:
  source=BACKUP/'crates'/crate if crate in MIGRATING else ROOT/'rust'/crate
  target=out/'snapshots'/crate;target.mkdir(parents=True,exist_ok=True)
  original_manifest=(source/'rust-anything.json').read_bytes();manifest=json.loads(original_manifest)
  if crate in MIGRATING:source_root=pathlib.Path(old[crate]['canonical_root'])
  else:source_root=(source/manifest['root']).resolve()
  raw=(source/'cases.jsonl').read_bytes();driver_bytes=(source/'.rust-anything/driver.py').read_bytes()
  # Detect concurrent source writes rather than accepting a mixed snapshot.
  assert (source/'cases.jsonl').read_bytes()==raw
  assert (source/'rust-anything.json').read_bytes()==original_manifest
  (target/'cases.jsonl').write_bytes(raw);(target/'driver.py').write_bytes(driver_bytes);(target/'manifest.json').write_bytes(original_manifest)
  modules={e['name']:str((source_root/e['file']).resolve()) for e in manifest['exports']}
  modules.update({e['name']:str((source_root/e['file']).resolve()) for e in manifest.get('classes',[])})
  pin=readjson(source/'pinned.json') if (source/'pinned.json').exists() else None
  records=[]
  for index,line in enumerate(raw.split(b'\n'),1):
   if line.strip():records.append({'line':index,'value':json.loads(line),'sha256':digest(line)})
  live=ROOT/'rust'/crate;live_manifest=json.loads((live/'rust-anything.json').read_bytes());live_root=(live/live_manifest['root']).resolve()
  live_modules={e['name']:str((live_root/e['file']).resolve()) for e in live_manifest['exports']+live_manifest.get('classes',[])}
  assert live_modules==modules,(crate,'canonical original modules changed')
  assert (live/'cases.jsonl').read_bytes()==raw,(crate,'current cases differ from preserved cases')
  spec={'live_manifest_sha256':digest((live/'rust-anything.json').read_bytes()),'live_cases_preserved_byte_identically':True,'live_canonical_modules_preserved':True,'crate':crate,'manifest_sha256':digest(original_manifest),'driver':str(target/'driver.py'),'driver_sha256':digest(driver_bytes),'cases_file_sha256':digest(raw),'modules':modules,'module_hashes':{k:digest(pathlib.Path(v).read_bytes()) for k,v in modules.items()},'cases':records,'pin':pin}
  path=target/'spec.json';save(path,spec);specs.append(path)
 return specs
def launch(spec,out):
 data=readjson(spec);crate=data['crate'];folder=out/'workers'/crate;folder.mkdir(parents=True,exist_ok=True);cwd=folder/'cwd';cwd.mkdir(exist_ok=True)
 env=os.environ.copy();env['PYTHONHASHSEED']='0';env['PYTHONDONTWRITEBYTECODE']='1';env.setdefault('QT_QPA_PLATFORM','offscreen');env['PYTHONPATH']=str(ROOT/'src')+os.pathsep+str(ROOT/'rust/reference')
 for variable in ['RUST_ANYTHING_NOW_MS','RUST_ANYTHING_SEED','RUST_ANYTHING_CASE']:env.pop(variable,None)
 for other in CRATES:
  name=other.removesuffix('-rs').replace('-','_').upper();env['RUST_ANYTHING_UNIT_'+name]='original'
 if data['pin']:
  env['RUST_ANYTHING_NOW_MS']=str(data['pin']['now_ms']);env['RUST_ANYTHING_SEED']=str(data['pin']['seed']);env['TZ']='UTC'
 result=subprocess.run([sys.executable,str(pathlib.Path(__file__).resolve()),'worker',str(spec),str(folder/'result.json')],cwd=cwd,env=env,capture_output=True,text=True,timeout=300)
 (folder/'stdout.txt').write_text(result.stdout);(folder/'stderr.txt').write_text(result.stderr)
 if result.returncode:raise RuntimeError(f'{crate}: worker exited {result.returncode}; see {folder}')
 return readjson(folder/'result.json')
def main(out):
 specs=snapshot(out);results=[]
 with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
  futures={pool.submit(launch,path,out):path for path in specs}
  for future in concurrent.futures.as_completed(futures):
   result=future.result();results.append(result);print(json.dumps({'completed':result['crate'],'validated':result['validated_count'],'candidates':len(result['hits']),'mismatches':len(result['failures'])}),flush=True)
 ledger=readjson(LEDGER);merged={}
 for result in sorted(results,key=lambda r:CRATES.index(r['crate'])):
  for item in result['hits']:
   old=merged.setdefault(item['id'],{k:v for k,v in item.items() if k not in ['matched_case_count','witnesses']});old.setdefault('matched_case_count',0);old['matched_case_count']+=item['matched_case_count'];old.setdefault('witnesses',[]);old['witnesses']=(old['witnesses']+item['witnesses'])[:5]
 evidence=readjson(out/'current-evidence.json');standing=readjson(out/'current-standing.json')
 uncovered={x['id'] for x in standing['blocking']['uncovered']}
 evidence_uncovered={x['id'] for x in evidence['entries'] if x['state']=='uncovered'}
 assert uncovered==evidence_uncovered,'standing/evidence disagree'
 observed=sorted(merged.values(),key=lambda x:x['id'])
 candidates=[x for x in observed if x['id'] in uncovered]
 already_matched=[x for x in observed if x['id'] not in uncovered]
 targets=[x for x in ledger['obligations'] if x['family'] in ['export','error-path']]
 unresolved=[x|{'reason':'No qualifying call/actual-raise event from a replay whose output and poststate matched; imports/data fields/autogenerated frames are not inferred.'} for x in targets if x['id'] not in merged]
 report={'schema':'douyinhehe/original-execution-binding-candidates@1','status':'REVIEW CANDIDATES ONLY; user decision required before any binding','repo':str(ROOT),'ledger':str(LEDGER),'ledger_sha256':digest(LEDGER.read_bytes()),'source_recordings':'preserved backups for four migrations; stable snapshots for three unchanged crates','case_hash_definition':'SHA256 of original UTF8 JSONL line excluding terminating LF','comparison':'preserved driver run_case/load/dec/enc/pin_clock; decoded typed floats/order and complete recorded output/poststate','trace_policy':'actual src/scripts Python FunctionDef call frames only; error requires exception at exact ledger site and RAISE_VARARGS opcode; business import frames excluded','cases':sum(r['case_count'] for r in results),'validated_cases':sum(r['validated_count'] for r in results),'failures':sum(len(r['failures']) for r in results),'standing_sha256':digest((out/'current-standing.json').read_bytes()),'evidence_sha256':digest((out/'current-evidence.json').read_bytes()),'observed_ids':len(observed),'already_matched_observations':already_matched,'candidate_ids':len(candidates),'candidates':candidates,'unresolved_target_ids':unresolved,'out_of_scope_ids':[x for x in ledger['obligations'] if x['family'] not in ['export','error-path']],'registry_unresolved_families_preserved':ledger['unresolved'],'units':[{k:v for k,v in r.items() if k not in ['hits','checks','failures','unusable_raise_sites']} for r in results]}
 save(out/'candidates.json',report);save(out/'unresolved.json',{'unresolved_target_ids':unresolved,'other_families':report['out_of_scope_ids'],'registry_unresolved':ledger['unresolved']})
 lines=['# Observed original execution candidates','','These are review candidates, not bindings, waivers or proof that a native unit is complete. No actual registry file was written.','',f"Preserved cases: {report['cases']}; exact verified output/poststate: {report['validated_cases']}; failures: {report['failures']}.",f"Observed target IDs: {len(observed)}; currently uncovered USER review candidates: {len(candidates)}; already automatically matched observations: {len(already_matched)}; unresolved export/error IDs: {len(unresolved)}.",'','Every original replay and its first qualifying event per ID are preserved in workers/*/original-replays.jsonl.gz, with exact expected recordings in snapshots/*/cases.jsonl. Full outputs, typed-fingerprint hashes, source/site hashes and case hashes are retained. Current live cases and canonical module paths are checked against the preserved copies.','','Only exact original Python function-call frames and actual exception/RAISE_VARARGS sites are mapped. Imports, class/data fields, autogenerated code, merely visited raise lines and propagated exceptions are excluded. Mocked boundaries remain explicit.','','| ID | Site | Verified witness |','|---|---|---|']
 for item in candidates:lines.append('| '+item['id'].replace('|','\\|')+' | '+item['site']+' | '+', '.join(w['reference'] for w in item['witnesses'][:3])+' |')
 (out/'REPORT.md').write_text('\n'.join(lines)+'\n')
 print(json.dumps({k:report[k] for k in ['cases','validated_cases','failures','candidate_ids']}),flush=True)
if __name__=='__main__':
 if sys.argv[1]=='worker':worker(sys.argv[2],sys.argv[3])
 else:main(pathlib.Path(sys.argv[1]).resolve())
