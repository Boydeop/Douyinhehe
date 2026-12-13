import ast,hashlib,json,pathlib
R=pathlib.Path('/workspace/Douyinhehe');B=pathlib.Path('/workspace/scratch/bridge-ownership-backup-20261212T155815Z');W=pathlib.Path('/workspace/scratch/bridge-ownership-work-20261212T155815Z')
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def j(p):return json.loads(p.read_bytes())
backup=j(B/'backup-manifest.json');rows=[]
for row in backup['crates']:
 c=row['crate'];old=B/'crates'/c;now=R/'rust'/c;a=j(old/'rust-anything.json');z=j(now/'rust-anything.json')
 verified=[]
 for f in row['files']:
  p=old/f['relative'];assert p.stat().st_size==f['bytes'] and sha(p)==f['sha256'];verified.append(f['relative'])
 expected=json.loads(json.dumps(a));expected['root']='../..';expected['unit']='rust/reference/'+a['unit']
 for key in ['exports','classes','js_only']:
  for x in expected.get(key,[]):
   if x.get('file'):x['file']='rust/reference/'+x['file']
 assert z==expected
 for entry in row['originals']:
  p=pathlib.Path(entry['canonical']);assert sha(p)==entry['sha256']
  assert (pathlib.Path(row['canonical_root'])/entry['written']).resolve()==p
 assert (now/z['root']).resolve()==R
 for x,y in zip(a['exports'],z['exports']):assert (pathlib.Path(row['canonical_root'])/x['file']).resolve()==(R/y['file']).resolve()
 raw=(old/'cases.jsonl').read_bytes();assert raw==(now/'cases.jsonl').read_bytes()
 for stage in ['first-record','second-record']:assert raw==(W/stage/c/'cases.jsonl').read_bytes()
 cases=[json.loads(s) for s in raw.split(b'\n') if s.strip()];inputs=[json.loads(s) for s in (W/'inputs'/(c+'.jsonl')).read_bytes().split(b'\n') if s.strip()]
 assert inputs==[{k:x[k] for k in ['fn','args','kwargs'] if k in x} for x in cases]
 unchanged=[]
 for p in old.rglob('*'):
  if p.is_file() and p.name in ['port.rs','pinned.json','pin.json','Cargo.toml','Cargo.lock','driver.py']:
   assert p.read_bytes()==(now/p.relative_to(old)).read_bytes();unchanged.append(str(p.relative_to(old)))
 gate=j(W/(c+'-gate.json'));assert gate['passed'] and gate['behavior']=={'matched':len(cases),'total':len(cases)}
 assert gate['comparison']=={'float_tolerance':None,'ignore_key_order':False,'messages':True,'unchecked_messages':0,'known_diffs':0,'dropped':0}
 rows.append({'crate':c,'backup_files_verified':len(verified),'case_count':len(cases),'cases_sha256':sha(old/'cases.jsonl'),'before_manifest_sha256':sha(old/'rust-anything.json'),'after_manifest_sha256':sha(now/'rust-anything.json'),'manifest_exact_expected_transformation':True,'case_bytes_equal_backup_both_records_and_current':True,'inputs_exact_ordered_projection_without_answers':True,'canonical_original_files_and_hashes_preserved':True,'unchanged_files':unchanged,'gate_sha256':sha(W/(c+'-gate.json')),'comparison':gate['comparison']})
out={'schema':'douyinhehe/independent-ownership-review@1','backup_manifest_sha256':sha(B/'backup-manifest.json'),'scope':'Read-only peer review; no metadata/cases/decisions/bindings modified by reviewer','rows':rows,'generated_codec_review':'Three pyconv.rs files are identical to already-reviewed current domain pyconv.rs. Generated facade changes add marker-shaped dict escaping; lib.rs changes only module doc paths. Inspected against current codegen_py.rs generator; normal-refresh owner evidence and exact fresh gates retained separately.','finding':'No remaining correctness issue within metadata/CWD/case preservation scope. Ownership does not create original business export bindings.'}
for c in ['storage-identity-rs','storage-project-rs','integrations-contract-rs']:assert (R/'rust'/c/'src/pyconv.rs').read_bytes()==(R/'rust/domain-rs/src/pyconv.rs').read_bytes()
(R/'rust/research/unit-execution-reach/ownership-peer-review.json').write_text(json.dumps(out,indent=2)+'\n')
print([(x['crate'],x['case_count']) for x in rows])
