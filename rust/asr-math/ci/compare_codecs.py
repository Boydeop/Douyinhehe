"""Finding lane: real native FFmpeg decode versus original PyAV and exact feature bits."""
import argparse,hashlib,json,subprocess,tempfile,wave
from pathlib import Path

def sha(data):return hashlib.sha256(data).hexdigest()
def main():
    p=argparse.ArgumentParser(description=__doc__)
    for n in ['binary','blas','source','output']:p.add_argument('--'+n,type=Path,required=True)
    a=p.parse_args();a.output.mkdir(parents=True,exist_ok=True)
    import av,numpy as np
    from faster_whisper.audio import decode_audio
    from faster_whisper.feature_extractor import FeatureExtractor
    from compare_features import run
    config=a.output/'config.json';config.write_text('{}');extractor=FeatureExtractor();cases=[]
    for name,codec,rate,ext in [('aac48-stereo','aac',48000,'m4a'),('mp3441','libmp3lame',44100,'mp3')]:
        target=a.output/(name+'.'+ext)
        encode=['ffmpeg','-hide_banner','-loglevel','error','-nostdin','-y','-i',str(a.source.resolve()),'-ac','2' if codec=='aac' else '1','-ar',str(rate),'-c:a',codec,'-b:a','128k',str(target)]
        subprocess.run(encode,check=True)
        expected=decode_audio(str(target.resolve()),sampling_rate=16000);again=decode_audio(str(target.resolve()),sampling_rate=16000)
        native_wav=a.output/(name+'-native.wav')
        command=['ffmpeg','-hide_banner','-loglevel','error','-nostdin','-y','-threads','2','-i',str(target.resolve()),'-map','0:a:0','-ac','1','-ar','16000','-c:a','pcm_s16le',str(native_wav)]
        subprocess.run(command,check=True)
        with wave.open(str(native_wav),'rb') as stream:
            assert stream.getnchannels()==1 and stream.getsampwidth()==2 and stream.getframerate()==16000
            actual=np.frombuffer(stream.readframes(stream.getnframes()),dtype='<i2').astype('f4')/np.float32(32768.)
        expected.tofile(a.output/(name+'-original-pcm.bin'));actual.tofile(a.output/(name+'-native-pcm.bin'))
        shared=min(expected.size,actual.size);expected_features=extractor(expected)
        report={'name':name,'encoded_sha256':sha(target.read_bytes()),'source_sha256':sha(a.source.read_bytes()),'encoding_argv':encode,'native_decode_argv':command,
            'original_decode_stable':bool(np.array_equal(expected.view('u4'),again.view('u4'))),'original_samples':expected.size,'native_samples':actual.size,
            'different_shared_pcm_bits':int(np.count_nonzero(expected[:shared].view('u4')!=actual[:shared].view('u4'))),'sample_count_difference':int(actual.size-expected.size),
            'original_pcm_sha256':sha(expected.tobytes()),'native_pcm_sha256':sha(actual.tobytes()),'features':{}}
        for label,data in [('original-pcm',expected),('native-pcm',actual)]:
            result=a.output/(name+'-'+label+'-features.bin');meta=run(a.binary.resolve(),'features',result,config,input=a.output/(name+'-'+label+'.bin'),blas=a.blas.resolve())
            values=np.fromfile(result,dtype='<f4').reshape((meta['rows'],meta['columns']))
            info={'original_shape':list(expected_features.shape),'native_shape':list(values.shape),'original_sha256':sha(expected_features.tobytes()),'native_sha256':sha(values.tobytes())}
            if expected_features.shape==values.shape:info['different_bits']=int(np.count_nonzero(expected_features.view('u4')!=values.view('u4')))
            report['features'][label]=info
        cases.append(report);print(name,'PCM different',report['different_shared_pcm_bits'],'sample-count delta',report['sample_count_difference'],'features',report['features'],flush=True)
    report={'schema':'douyinhehe/asr-codec-finding@1','scope':'untrimmed PCM/features; no VAD or decoder substitution; findings not tolerated differences',
        'pyav':av.__version__,'pyav_libraries':av.library_versions,'ffmpeg':subprocess.check_output(['ffmpeg','-version'],text=True).splitlines()[:4],'cases':cases}
    (a.output/'report.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
if __name__=='__main__':main()
