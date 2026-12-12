"""Read-only: original PCM/VAD input, original FeatureExtractor twice, native bits.
No oracle values are used by the native computation. Artifacts are diagnostic,
never production runtime inputs or tolerated/normalized golden replacements.
"""
import argparse, hashlib, json, os, subprocess, importlib.metadata, inspect
from pathlib import Path

def sha(data): return hashlib.sha256(data).hexdigest()
def run(binary, mode, target, config, **values):
    target.unlink(missing_ok=True)
    args=[str(binary),'--mode',mode,'--output',str(target),'--config',str(config)]
    for key,value in values.items():args.extend(['--'+key.replace('_','-'),str(value)])
    p=subprocess.run(args,capture_output=True,text=True,timeout=240,check=False)
    result=json.loads(p.stdout.splitlines()[-1]) if p.stdout.splitlines() else {}
    if (p.returncode==0) != ('error' not in result): raise RuntimeError(f'Native math status/result mismatch: {p.stderr[-3000:]}')
    if p.returncode and 'error' not in result: raise RuntimeError(f'Native math failed: {p.stderr[-3000:]}')
    return result

def main():
    p=argparse.ArgumentParser(description=__doc__)
    for name in ['binary','blas','vad','fixtures','output']:p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--config',type=Path)
    a=p.parse_args();a.binary=a.binary.resolve();a.output.mkdir(parents=True,exist_ok=True)
    import numpy as np
    from faster_whisper.audio import decode_audio
    from faster_whisper.feature_extractor import FeatureExtractor
    import faster_whisper.vad as vad
    vad.get_vad_model=lambda:vad.SileroVADModel(str(a.vad.resolve()))
    config=json.loads(a.config.read_text()) if a.config else {}
    config={key:value for key,value in config.items() if key in inspect.signature(FeatureExtractor.__init__).parameters}
    extractor=FeatureExtractor(**config)
    cp=a.output/'config.json';cp.write_text(json.dumps(config))
    def comparison(expected,actual):
        return {'shape':list(expected.shape),'cells':expected.size,'different_bits':int(np.count_nonzero(expected.view('u4')!=actual.view('u4'))),
            'original_sha256':sha(expected.tobytes()),'native_sha256':sha(actual.tobytes())}
    stages={}
    for mode,expected in [('filters',extractor.mel_filters),('hann',np.hanning(extractor.n_fft+1)[:-1].astype('f4'))]:
        target=a.output/(mode+'.bin');metadata=run(a.binary,mode,target,cp)
        if 'error' in metadata:raise RuntimeError(f'Native {mode} unexpectedly failed: {metadata}')
        actual=np.fromfile(target,dtype='<f4').reshape(expected.shape)
        stages[mode]=comparison(expected,actual)
    cases=[]
    for name in ['mandarin-short','mandarin-pauses','mandarin-long','silence']:
        file=a.fixtures/(name+'.wav');directory=a.output/name;directory.mkdir(exist_ok=True)
        audio=decode_audio(str(file.resolve()),sampling_rate=extractor.sampling_rate)
        chunks=vad.get_speech_timestamps(audio)
        speech=np.concatenate([audio[row['start']:row['end']] for row in chunks]) if chunks else np.array([],dtype='f4')
        speech.tofile(directory/'speech.bin')
        def original():
            try:return {'ok':extractor(speech)}
            except Exception as error:return {'error':{'kind':type(error).__name__,'message':str(error)}}
        first,second=original(),original()
        meta=run(a.binary,'features',directory/'native.bin',cp,input=directory/'speech.bin',blas=a.blas.resolve())
        if 'error' in first:
            result={'name':name,'audio_sha256':sha(file.read_bytes()),'speech_sha256':sha(speech.tobytes()),'speech_chunks':chunks,
                'original_stable':first==second,'native':meta,'original_error':first['error'],'exact_error':meta.get('error')==first['error']}
            cases.append(result);print(name,'exact error',result['exact_error'],flush=True);continue
        if 'error' in meta:raise RuntimeError(f'Native features unexpectedly failed: {meta}')
        expected,again=first['ok'],second['ok']
        actual=np.fromfile(directory/'native.bin',dtype='<f4').reshape((meta['rows'],meta['columns']))
        if actual.shape!=expected.shape:raise RuntimeError(f'Shape mismatch {name}')
        result={'name':name,'audio_sha256':sha(file.read_bytes()),'speech_sha256':sha(speech.tobytes()),'speech_chunks':chunks,
            'original_stable':bool(np.array_equal(expected.view('u4'),again.view('u4'))),'native':meta,**comparison(expected,actual)}
        indices=np.argwhere(expected.view('u4')!=actual.view('u4'))[:12]
        result['first_differences']=[{'mel':int(m),'frame':int(t),'expected_bits':int(expected.view('u4')[m,t]),'actual_bits':int(actual.view('u4')[m,t])} for m,t in indices]
        expected.tofile(directory/'original.bin');cases.append(result)
        print(name,result['different_bits'],'/',result['cells'],flush=True)
    report={'schema':'douyinhehe/asr-math-exact@1','comparison':'float32 bits; no tolerance or accepted differences',
        'packages':{n:importlib.metadata.version(n) for n in ['numpy','faster-whisper','av','onnxruntime']},
        'config':config,'stages':stages,'cases':cases,'numpy_disabled':os.environ.get('NPY_DISABLE_CPU_FEATURES',''),
        'passed':all(c['original_stable'] and (c.get('exact_error',False) if 'original_error' in c else c['different_bits']==0) for c in cases) and all(s['different_bits']==0 for s in stages.values())}
    (a.output/'report.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
    return 0 if report['passed'] else 1
if __name__=='__main__':raise SystemExit(main())
