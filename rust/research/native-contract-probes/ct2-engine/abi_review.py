"""Ordinary local ABI/error ownership checks; no models, network or service calls."""
import sys
import ctypes as C
import concurrent.futures,json,hashlib
from pathlib import Path
ROOT=Path('/workspace/Douyinhehe')
FOLDER=Path(sys.argv[1] if len(sys.argv)>1 else '/workspace/scratch/ct2-native-prepared')
EXPECTED_ABI=int(sys.argv[2]) if len(sys.argv)>2 else 1
lib=C.CDLL(str(FOLDER/'libdouyin_ct2_bridge.so'))
class Options(C.Structure):
 _fields_=[('beam_size',C.c_size_t),('patience',C.c_float),('length_penalty',C.c_float),('repetition_penalty',C.c_float),('no_repeat_ngram_size',C.c_size_t),('max_length',C.c_size_t),('sampling_topk',C.c_size_t),('sampling_temperature',C.c_float),('num_hypotheses',C.c_size_t),('return_scores',C.c_uint32),('return_no_speech_prob',C.c_uint32),('max_initial_timestamp_index',C.c_size_t),('suppress_blank',C.c_uint32),('suppress_tokens',C.POINTER(C.c_int32)),('suppress_count',C.c_size_t)]
class ModelInfo(C.Structure):_fields_=[('n_mels',C.c_size_t),('num_languages',C.c_size_t),('multilingual',C.c_uint32)]
class ResultInfo(C.Structure):_fields_=[('hypotheses',C.c_size_t),('scores',C.c_size_t),('no_speech_prob',C.c_float)]
class ErrorInfo(C.Structure):_fields_=[('kind',C.c_uint32),('message_bytes',C.c_size_t)]
def bind(name,result,args):
 fn=getattr(lib,'ct2_bridge_'+name);fn.restype=result;fn.argtypes=args;return fn
u64=C.c_uint64;size=C.c_size_t;u32=C.c_uint32
info=bind('error_info',ErrorInfo,[u64]);copy=bind('error_copy',u32,[u64,C.c_void_p,size])
create=bind('model_create',u64,[C.c_void_p,size,u32,size,C.POINTER(u64),C.POINTER(ModelInfo)])
encode=bind('encode',u64,[u64,C.POINTER(C.c_float),size,size,size,C.POINTER(u64)])
generate=bind('generate',u64,[u64,u64,C.POINTER(size),size,C.POINTER(Options),C.POINTER(u64),C.POINTER(ResultInfo)])
tokens=bind('tokens_size',u64,[u64,size,C.POINTER(size)])
for name,structure in [('options',Options),('model_info',ModelInfo),('result_info',ResultInfo),('error_info',ErrorInfo)]:
 actual=bind(name+'_size',size,[])();assert actual==C.sizeof(structure),(name,actual,C.sizeof(structure))
assert bind('abi_version',u32,[])()==EXPECTED_ABI

def take(handle,wrong_capacity=False):
 assert handle
 record=info(handle);assert record.message_bytes>0
 if wrong_capacity:
  too_short=C.create_string_buffer(record.message_bytes)
  assert copy(handle,too_short,record.message_bytes-1)==0
  assert info(handle).message_bytes==record.message_bytes
 buffer=C.create_string_buffer(record.message_bytes)
 assert copy(handle,buffer,record.message_bytes)==1
 message=buffer.raw.decode('utf8')
 assert info(handle).message_bytes==0
 assert copy(handle,buffer,record.message_bytes)==0
 return record.kind,message

sentinel=u64(1234567);mi=ModelInfo()
kind,message=take(create(None,1,0,2,C.byref(sentinel),C.byref(mi)))
assert (kind,message)==(2,'Null bridge buffer') and sentinel.value==1234567
sample=(C.c_float*1)(1.)
kind,message=take(encode(999,sample,1,2**64-1,2,C.byref(sentinel)))
assert (kind,message)==(2,'Invalid encoder input dimensions')
kind,message=take(encode(999,None,0,0,0,C.byref(sentinel)))
assert (kind,message)==(2,'Invalid encoder input dimensions')
ri=ResultInfo();options=Options();options.suppress_count=1
kind,message=take(generate(999,999,None,0,C.byref(options),C.byref(sentinel),C.byref(ri)))
assert (kind,message)==(2,'Null bridge buffer')
options.suppress_count=0
kind,message=take(generate(999,999,None,0,C.byref(options),C.byref(sentinel),C.byref(ri)))
assert (kind,message)==(2,'Encoder handle belongs to another model')

# Hold distinguishable, UTF8-bearing native errors simultaneously, then release
# them from concurrent callers in a different order than their creation.
owned=[]
for i in range(80):
 path=('/tmp/independent-missing-model-'+str(i)+'-中文-😀-'+'x'*300).encode()
 handle=u64();metadata=ModelInfo()
 status=create(path,len(path),0,2,C.byref(handle),C.byref(metadata))
 assert handle.value==0
 owned.append((status,path.decode()))
def worker(pair):
 status,path=pair;kind,message=take(status,True)
 assert kind==1 and path in message,(kind,path,message)
 return len(message.encode())
with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
 sizes=list(pool.map(worker,reversed(owned)))

# Freeing an already absent registry object is idempotent; no cross-object
# result or error ownership is affected.
for name in ['model_free','encoded_free','result_free']:
 free=bind(name,None,[u64]);free(2**64-1);free(2**64-1)
manifest=json.loads((FOLDER/'ct2-runtime.json').read_text())
assert manifest['ctranslate2_version']=='4.9.1'
assert manifest['wheel_sha256']=='18fe1f6a241265b1269ad087f613d7b0fc0d8aac44b3e6eeb36285339918e336'
assert manifest['engine_files']['libctranslate2-5cf58fc0.so.4.9.1']['sha256']=='affabfb12e133b0e466f5168463169b444992500fec8529bf6ef79617c320623'
assert manifest['engine_files']['libgomp-e985bcbb.so.1.0.0']['sha256']=='25b19bcd491ab3a317c65c9b6a44b3075f8ab25a57b901cfa1ee6c0d6ea206ac'
for field,file in [('shim_cpp_sha256',ROOT/'rust/ct2-engine/native/bridge.cpp'),('shim_header_sha256',ROOT/'rust/ct2-engine/native/ct2_bridge.h'),('shim_sha256',FOLDER/'libdouyin_ct2_bridge.so')]:
 assert hashlib.sha256(file.read_bytes()).hexdigest()==manifest[field]
for name,record in manifest['engine_files'].items():
 assert hashlib.sha256((FOLDER/name).read_bytes()).hexdigest()==record['sha256']
print(json.dumps({'abi_version':EXPECTED_ABI,'pod_sizes':{n:C.sizeof(t) for n,t in [('options',Options),('model_info',ModelInfo),('result_info',ResultInfo),('error_info',ErrorInfo)]},'distinct_owned_errors':len(owned),'copy_retry_and_single_consumption':True,'threads':8,'max_message_bytes':max(sizes),'null_and_dimension_error_types':True,'output_unchanged_on_error':True,'absent_release_idempotent':True,'source_and_component_hashes_match':True,'model_inference':'not exercised; no weights'},indent=2))
