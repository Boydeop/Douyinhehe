import json,subprocess,tempfile
from pathlib import Path
fixtures=[('json_timestamp',{'vocabulary.json':json.dumps(['a','<|endoftext|>','<|notimestamps|>','<|0.00|>','<|0.02|>']).encode(),'vocabulary.txt':b'ignored\n'}),('json_append_eot',{'vocabulary.json':b'["a","b"]'}),('json_empty',{'vocabulary.json':b'[]'}),('json_duplicates',{'vocabulary.json':b'["a","a","<|endoftext|>"]'}),('json_duplicate_eot',{'vocabulary.json':b'["<|endoftext|>","a","<|endoftext|>"]'}),('json_bom',{'vocabulary.json':b'\xef\xbb\xbf["a","<|endoftext|>"]'}),('text_empty',{'vocabulary.txt':b''}),('text_lf',{'vocabulary.txt':b'a\nb\n'}),('text_all_crlf',{'vocabulary.txt':b'a\r\nb\r\n'}),('text_mixed_crlf_lf',{'vocabulary.txt':b'a\r\nb\n\n'}),('text_double_cr',{'vocabulary.txt':b'a\r\r\nb\r\n'}),('text_final_cr',{'vocabulary.txt':b'a\r'}),('text_incomplete_line',{'vocabulary.txt':b'a\nb'}),('text_emptyline',{'vocabulary.txt':b'\n'}),('text_blank_cr',{'vocabulary.txt':b'\r\n\n'})]
rows=[]
with tempfile.TemporaryDirectory(prefix='asr-vocabulary-independent-') as td:
 for name,files in fixtures:
  folder=Path(td)/name;folder.mkdir()
  for file,data in files.items():(folder/file).write_bytes(data)
  def run(binary):
   p=subprocess.run([binary,str(folder)],capture_output=True,text=True);return {'status':p.returncode,'answer':json.loads(p.stdout)}
  cpp=run('/tmp/asr-vocabulary-review/ct2-vocabulary');rust=run('/workspace/scratch/rust-target/debug/asr-vocabulary-review')
  row={'fixture':name,'actual_cpp':cpp,'extracted_rust':rust}
  if 'tokens' in cpp['answer'] and 'tokens' in rust['answer']:
   row['token_lists_match']=cpp['answer']['tokens']==rust['answer']['tokens']
   row['integer_prompt_roundtrip_preserved']=cpp['answer']['roundtrip_ids']==list(range(len(cpp['answer']['tokens'])))
  rows.append(row)
print(json.dumps({'fixtures':len(rows),'results':rows},ensure_ascii=False,indent=2))
