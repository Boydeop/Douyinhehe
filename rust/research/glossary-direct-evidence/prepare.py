from pathlib import Path
import json, shutil, hashlib,sys
base=Path('/workspace/scratch/glossary-direct-experiment');root=base/'user-data'/'Douyinhehe'
def reset():
 if root.exists():shutil.rmtree(root)
 folder=root/'glossaries';folder.mkdir(parents=True)
 (folder/'Existing.json').write_text('{" 保湿 ": " ẩm ", "x": "one"}',encoding='utf-8')
 (folder/'Invalid JSON.json').write_text('{bad}',encoding='utf-8')
 (folder/'Invalid terms.json').write_text('{"x": 3}',encoding='utf-8')
 (folder/'Bad UTF8.json').write_bytes(bytes([255]))
 (folder/'Directory.json').mkdir()
if len(sys.argv)>1 and sys.argv[1]=='reset':reset();print('Reset isolated fixtures only');raise SystemExit
cases=[]
def add(fn,*args,**extra):cases.append({'fn':fn,'args':list(args),**extra})
for value in [{},None,[],True,0,1.0,'text',{' x ':' y '},{'': 'x'},{'x':''},{'x':1},{'x':'v'*121},{'x'*81:'v'},{'中':'Việt',' A ':' one ','A':'two'},{'😀'*80:'v'*120},{str(i):'x' for i in range(100)},{str(i):'x' for i in range(101)},{'$dict':[['$int','literal']]},{'$dict':[[1,'not string key']]}]:add('validate_glossary',value)
for niche in ['Gia dụng','Mỹ phẩm','Nhà bếp','Unknown',' ','','../bad','a/b','a'*60,'a'*61,'a\u200d','a\u302a','中文','Ⅷ',None,1,{}, {'$bytes':[97]}]:add('glossary_path',niche)
for niche in ['Gia dụng','Mỹ phẩm','Nhà bếp','Unknown','Existing','Invalid JSON','Invalid terms','Directory','Bad UTF8','Sequence']:add('load_glossary',niche)
add('save_glossary','Sequence',{' 收纳 ':' dọn ','折叠':'gấp'})
add('load_glossary','Sequence')
add('save_glossary','Sequence',{'x':'second'})
add('load_glossary','Sequence')
add('save_glossary','SavedFile',{'甲':'A','乙':'B'})
add('load_glossary','SavedFile')
add('save_glossary','../bad',{'x':1})
add('save_glossary','../bad',{'x':'valid'})
add('save_glossary','SavedFile',{'x':1})
add('glossary_path')
add('glossary_path','a','b')
add('glossary_path',**{'kwargs':{'niche':'kwarg'}})
add('load_glossary',**{'kwargs':{'unknown':'x'}})
(base/'inputs.jsonl').write_text(''.join(json.dumps(c,ensure_ascii=True)+'\n' for c in cases))
reset();print(json.dumps({'cases':len(cases),'isolated_user_data':str(root)}))
