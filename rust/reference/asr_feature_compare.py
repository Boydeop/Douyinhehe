"""Diagnostic only: quantify exact pre-encoder tensor differences, never forgive them."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import inspect
import os


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('rust-binary','audio','vad-model','runtime','output-dir'):parser.add_argument('--'+name,required=True,type=Path)
    parser.add_argument('--model-dir',type=Path)
    parser.add_argument('--original-report',type=Path,help='Diagnose native decoding with exact original tensor; ordinary parity remains separate')
    args=parser.parse_args();args.output_dir.mkdir(parents=True,exist_ok=True)
    import numpy as np
    from faster_whisper.audio import decode_audio
    from faster_whisper.feature_extractor import FeatureExtractor
    import faster_whisper.vad as vad
    vad.get_vad_model=lambda:vad.SileroVADModel(str(args.vad_model.resolve()))
    config={}
    if args.model_dir and (args.model_dir/'preprocessor_config.json').is_file():
        config=json.loads((args.model_dir/'preprocessor_config.json').read_text())
    config={key:value for key,value in config.items() if key in inspect.signature(FeatureExtractor.__init__).parameters}
    extractor=FeatureExtractor(**config)
    audio=decode_audio(str(args.audio.resolve()),sampling_rate=extractor.sampling_rate)
    chunks=vad.get_speech_timestamps(audio)
    speech=np.concatenate([audio[row['start']:row['end']] for row in chunks]) if chunks else np.array([],dtype=np.float32)
    expected=extractor(speech)
    (args.output_dir/'original-f32.bin').write_bytes(expected.tobytes())
    command=[str(args.rust_binary.resolve()),'--mode','features','--audio',str(args.audio.resolve()),'--vad-model',str(args.vad_model.resolve()),'--runtime',str(args.runtime.resolve()),'--output',str((args.output_dir/'native-f32.bin').resolve())]
    if args.model_dir:command.extend(['--model-dir',str(args.model_dir.resolve())])
    result=subprocess.run(command,text=True,capture_output=True,check=True)
    metadata=json.loads(result.stdout.splitlines()[-1]);shape=(metadata['rows'],metadata['columns'])
    actual=np.fromfile(args.output_dir/'native-f32.bin',dtype='<f4').reshape(shape)
    report={'schema':'douyinhehe/asr-features-diagnostic@1','diagnostic_only':True,'numpy_version':np.__version__,'input_sha256':hashlib.sha256(args.audio.read_bytes()).hexdigest(),'original_features_sha256':hashlib.sha256(expected.tobytes()).hexdigest(),'native_features_sha256':hashlib.sha256(actual.tobytes()).hexdigest(),'original_shape':list(expected.shape),'native_shape':list(actual.shape),'speech_chunks':chunks,'config':config,'exact_equal':expected.shape==actual.shape and bool(np.array_equal(expected.view('u4'),actual.view('u4')))}
    if expected.shape==actual.shape:
        bad=expected.view('u4')!=actual.view('u4');difference=np.abs(expected.astype('f8')-actual.astype('f8'))
        report.update({'cells':expected.size,'different_bits':int(bad.sum()),'max_absolute_difference':float(difference.max()),'mean_absolute_difference':float(difference.mean())})
        indices=np.argwhere(bad)[:12]
        report['first_differences']=[{'mel':int(m),'frame':int(t),'original':float(expected[m,t]),'native':float(actual[m,t]),'original_bits':int(expected.view('u4')[m,t]),'native_bits':int(actual.view('u4')[m,t])} for m,t in indices]
    if args.original_report:
        if not args.model_dir:parser.error('--original-report requires --model-dir')
        original=json.loads(args.original_report.read_text())
        if not original['original_stable']:raise RuntimeError('Cannot diagnose against unstable original')
        target=args.output_dir/'native-from-original-tensor.srt'
        command=[str(args.rust_binary.resolve()),'--audio',str(args.audio.resolve()),'--model-dir',str(args.model_dir.resolve()),'--vad-model',str(args.vad_model.resolve()),'--runtime',str(args.runtime.resolve()),'--output',str(target.resolve()),'--features-input',str((args.output_dir/'original-f32.bin').resolve()),'--seed',str(original['seed']),'--threads',str(original['threads'])]
        process=subprocess.run(command,text=True,capture_output=True,timeout=1800,env=os.environ|{'DOUYIN_ASR_DIAGNOSTIC_TRACE':'1'})
        (args.output_dir/'injected-native-stdout.txt').write_text(process.stdout)
        (args.output_dir/'injected-native-stderr.txt').write_text(process.stderr)
        lines=[line for line in process.stdout.splitlines() if line.startswith('{')]
        result=json.loads(lines[-1]) if lines else {'status':'process_error','returncode':process.returncode,'stderr':process.stderr[-1000:]}
        if result['status']=='ok':result={'status':'ok','bytes':target.read_bytes().hex()}
        elif result['status']=='error':result={key:result[key] for key in ('status','kind','message')}|{'target_exists':target.exists()}
        report['injected_features_decode']={'original':original['original'][0],'native':result,'exact_match':result==original['original'][0],'native_trace':[json.loads(line[len('ASR_DIAGNOSTIC '):]) for line in process.stderr.splitlines() if line.startswith('ASR_DIAGNOSTIC ')]}
    (args.output_dir/'diagnostic.json').write_text(json.dumps(report,indent=2,ensure_ascii=False))
    print(json.dumps(report,ensure_ascii=False))
    if os.environ.get('GITHUB_ACTIONS')=='true':
        brief={key:report.get(key) for key in ('different_bits','cells','max_absolute_difference','mean_absolute_difference')}
        if 'injected_features_decode' in report:
            decode=report['injected_features_decode']
            brief['identical_tensor_decode_exact']=decode['exact_match']
            brief['original_outcome']=decode['original']
            brief['injected_native_outcome']=decode['native']
            def trace_summary(trace):
                summaries=[]
                for row in trace:
                    if row['stage']!='attempt':continue
                    result=row.get('results',[row])[0]
                    summaries.append({'temperature':row.get('temperature',row.get('options',{}).get('sampling_temperature',0)),
                        'score':result.get('score'),'no_speech_prob':result.get('no_speech_prob'),
                        'tokens':result.get('tokens',[])[:30],'token_count':len(result.get('tokens',[]))})
                    if len(summaries)==2:break
                return summaries
            brief['original_attempts']=trace_summary(original.get('original_decode_trace',[[]])[0])
            brief['native_attempts']=trace_summary(original.get('native_decode_trace',[]))
            brief['injected_attempts']=trace_summary(decode['native_trace'])
            for name,trace in [('original',original.get('original_decode_trace',[[]])[0]),('native',original.get('native_decode_trace',[])),('injected',decode['native_trace'])]:
                brief[name+'_first_encoder_input']=next((row for row in trace if row['stage']=='encoder_input'),None)
        message=json.dumps(brief,ensure_ascii=False)[:5500].replace('%','%25').replace('\r','%0D').replace('\n','%0A')
        print(f'::notice title=ASR controlled feature/backend diagnostic::{args.audio.name}: {message}')


if __name__=='__main__':main()
