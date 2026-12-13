"""Actual native vocabulary API fixtures and ordinary caller-buffer checks."""
import ctypes as C, json,os,subprocess,tempfile
from pathlib import Path
RUNTIME=Path('/workspace/scratch/ct2-native-prepared-v2')
lib=C.CDLL(str(RUNTIME/'libdouyin_ct2_bridge.so'))
class ErrorInfo(C.Structure):_fields_=[('kind',C.c_uint32),('message_bytes',C.c_size_t)]
inspect=lib.ct2_bridge_vocabulary_inspect
inspect.argtypes=[C.c_void_p,C.c_size_t,C.c_void_p,C.c_size_t,C.POINTER(C.c_size_t)];inspect.restype=C.c_uint64
info=lib.ct2_bridge_error_info;info.argtypes=[C.c_uint64];info.restype=ErrorInfo
copy=lib.ct2_bridge_error_copy;copy.argtypes=[C.c_uint64,C.c_void_p,C.c_size_t];copy.restype=C.c_uint32

def error(status):
 record=info(status);buf=C.create_string_buffer(record.message_bytes);assert copy(status,buf,record.message_bytes)==1
 return record.kind,buf.raw.decode()
def read(folder):
 path=str(folder).encode();required=C.c_size_t()
 assert inspect(path,len(path),None,0,C.byref(required))==0
 short=C.create_string_buffer(b'q'*(required.value-1),required.value-1);unchanged=C.c_size_t(777)
 status=inspect(path,len(path),short,len(short),C.byref(unchanged))
 assert error(status)==(2,'Incorrect vocabulary inspection output capacity')
 assert short.raw==b'q'*len(short) and unchanged.value==777
 output=C.create_string_buffer(required.value)
 assert inspect(path,len(path),output,len(output),C.byref(required))==0
 return json.loads(output.raw)
fixtures=[('json_timestamp',{'vocabulary.json':json.dumps(['a','<|endoftext|>','<|notimestamps|>','<|0.00|>','<|0.02|>']).encode(),'vocabulary.txt':b'ignored\n'}),('json_append_eot',{'vocabulary.json':b'["a","b"]'}),('json_empty',{'vocabulary.json':b'[]'}),('json_duplicates',{'vocabulary.json':b'["a","a","<|endoftext|>"]'}),('json_duplicate_eot',{'vocabulary.json':b'["<|endoftext|>","a","<|endoftext|>"]'}),('json_bom',{'vocabulary.json':b'\xef\xbb\xbf["a","<|endoftext|>"]'}),('text_empty',{'vocabulary.txt':b''}),('text_lf',{'vocabulary.txt':b'a\nb\n'}),('text_all_crlf',{'vocabulary.txt':b'a\r\nb\r\n'}),('text_mixed_crlf_lf',{'vocabulary.txt':b'a\r\nb\n\n'}),('text_double_cr',{'vocabulary.txt':b'a\r\r\nb\r\n'}),('text_final_cr',{'vocabulary.txt':b'a\r'}),('text_incomplete_line',{'vocabulary.txt':b'a\nb'}),('text_emptyline',{'vocabulary.txt':b'\n'}),('text_blank_cr',{'vocabulary.txt':b'\r\n\n'})]
rows=[]
with tempfile.TemporaryDirectory(prefix='ct2-vocabulary-review-') as td:
 for name,files in fixtures:
  folder=Path(td)/name;folder.mkdir()
  for file,data in files.items():(folder/file).write_bytes(data)
  cpp=subprocess.run(['/tmp/asr-vocabulary-review/ct2-vocabulary-sdk',str(folder)],capture_output=True,text=True,check=True)
  want=json.loads(cpp.stdout);actual=read(folder);assert actual==want,(name,want,actual)
  rows.append({'fixture':name,'matched':True,'answer':actual})
  if name in ['json_bom','json_duplicates','text_mixed_crlf_lf']:
   # The public Rust client must canonicalize even a bare filename override and
   # perform both copies correctly; this same absolute-path step serves Windows.
   p=subprocess.run(['/workspace/scratch/rust-target/debug/ct2-client-review',str(folder)],cwd=RUNTIME,env=os.environ|{'DOUYINHEHE_CT2_BRIDGE':'libdouyin_ct2_bridge.so'},capture_output=True,text=True)
   assert p.returncode==0 and json.loads(p.stdout)==want,(name,p.returncode,p.stdout,p.stderr)
print(json.dumps({'native_sdk_version':'4.9.1','abi':2,'fixtures':len(rows),'matched':len(rows),'capacity_errors_preserve_output':True,'relative_rust_client_loads':3,'windows_execution':'not performed; native ModelFileReader owns Windows CRT handling','results':rows},indent=2))
