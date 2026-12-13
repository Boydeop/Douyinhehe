"""Compare real native ASR to the preserved application's SRT boundary.

Model weights, tokenizer, VAD and audio are caller-supplied real files. No canned
transcript is used. The original runs twice and must agree before Rust is judged.
Run from the repository root with PYTHONPATH=src using the reference environment.
"""
import argparse
import hashlib
import importlib.metadata
import json
import os
from pathlib import Path
import subprocess
import sys


def digest(path):
    h=hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda:stream.read(1024*1024),b""):
            h.update(block)
    return h.hexdigest()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rust-binary",required=True,type=Path)
    parser.add_argument("--model-dir",type=Path)
    parser.add_argument("--vad-only",action="store_true",help="Compare actual Silero inference/chunks without Whisper weights")
    parser.add_argument("--audio",required=True,type=Path)
    parser.add_argument("--vad-model",required=True,type=Path)
    parser.add_argument("--runtime",type=Path)
    parser.add_argument("--output-dir",required=True,type=Path)
    parser.add_argument("--device",default="cpu")
    parser.add_argument("--threads",type=int,default=2)
    parser.add_argument("--seed",type=int,default=42)
    args=parser.parse_args()
    if not args.vad_only and not args.model_dir:parser.error("--model-dir is required unless --vad-only")
    args.output_dir.mkdir(parents=True,exist_ok=True)
    import ctranslate2
    import faster_whisper.vad as vad
    from faster_whisper.vad import SileroVADModel
    from douyinhehe.resources import configure_threads
    from douyinhehe.subtitles import transcribe_to_srt,_whisper_model
    from faster_whisper.transcribe import WhisperModel
    original_generate=WhisperModel.generate_with_fallback
    original_encode=WhisperModel.encode
    decode_trace=[]
    def encode_trace(self,features):
        import numpy as np
        data=np.ascontiguousarray(features,dtype='<f4')
        decode_trace.append({'stage':'encoder_input','shape':list(data.shape),
            'sha256':hashlib.sha256(data.tobytes()).hexdigest()})
        return original_encode(self,features)
    WhisperModel.encode=encode_trace
    class ModelTrace:
        def __init__(self,model):self.model=model
        def __getattr__(self,name):return getattr(self.model,name)
        def generate(self,*positional,**keywords):
            results=self.model.generate(*positional,**keywords)
            decode_trace.append({'stage':'attempt','options':keywords,'prompt':positional[1],
                'results':[{'tokens':result.sequences_ids[0],'score':result.scores[0],
                    'no_speech_prob':result.no_speech_prob} for result in results]})
            return results
    def generate_trace(self,*positional,**keywords):
        native=self.model
        self.model=ModelTrace(native)
        try:
            result=original_generate(self,*positional,**keywords)
            decode_trace.append({'stage':'window','tokens':result[0].sequences_ids[0],
                'avg_logprob':result[1],'temperature':result[2],'compression_ratio':result[3],
                'no_speech_prob':result[0].no_speech_prob})
            return result
        finally:self.model=native
    WhisperModel.generate_with_fallback=generate_trace
    configure_threads(args.threads)
    # Explicit model injection assures the exact same VAD asset on both sides.
    vad.get_vad_model=lambda:SileroVADModel(str(args.vad_model.resolve()))
    outcomes=[]
    traces=[]
    for index in range(2):
        decode_trace.clear()
        _whisper_model.cache_clear()
        ctranslate2.set_random_seed(args.seed)
        target=args.output_dir/f"python-{index}.srt"
        try:
            if args.vad_only:
                from faster_whisper.audio import decode_audio
                chunks=vad.get_speech_timestamps(decode_audio(str(args.audio.resolve())))
                outcomes.append({"status":"ok","chunks":chunks})
            else:
                transcribe_to_srt(args.audio,target,model_name=str(args.model_dir.resolve()),device=args.device)
                outcomes.append({"status":"ok","bytes":target.read_bytes().hex()})
        except Exception as error:
            outcomes.append({"status":"error","kind":type(error).__name__,"message":str(error),"target_exists":target.exists()})
        traces.append(list(decode_trace))
    report={"schema":"douyinhehe/asr-parity@1","mode":"vad" if args.vad_only else "asr","python_packages":{name:importlib.metadata.version(name) for name in ("faster-whisper","ctranslate2","onnxruntime","av")},"audio_sha256":digest(args.audio),"model_sha256":digest(args.model_dir/"model.bin") if args.model_dir else None,"tokenizer_sha256":digest(args.model_dir/"tokenizer.json") if args.model_dir else None,"vad_sha256":digest(args.vad_model),"device":args.device,"threads":args.threads,"seed":args.seed,"original_stable":outcomes[0]==outcomes[1],"original":outcomes}
    report['original_decode_trace']=traces
    if not report["original_stable"]:
        report["status"]="blocked: original is unstable"
    else:
        target=args.output_dir/"native.srt"
        command=[str(args.rust_binary.resolve()),"--vad-model",str(args.vad_model.resolve()),"--audio",str(args.audio.resolve()),"--output",str(target.resolve()),"--device",args.device,"--threads",str(args.threads),"--seed",str(args.seed)]
        if args.vad_only:command.extend(["--mode","vad"])
        elif args.model_dir:command.extend(["--model-dir",str(args.model_dir.resolve())])
        if args.runtime:command.extend(["--runtime",str(args.runtime.resolve())])
        process=subprocess.run(command,text=True,capture_output=True,timeout=1800,env=os.environ|{'DOUYIN_ASR_DIAGNOSTIC_TRACE':'1'})
        (args.output_dir/"native-stdout.txt").write_text(process.stdout,encoding="utf-8")
        (args.output_dir/"native-stderr.txt").write_text(process.stderr,encoding="utf-8")
        lines=[line for line in process.stdout.splitlines() if line.startswith("{")]
        native=json.loads(lines[-1]) if lines else {"status":"process_error","returncode":process.returncode,"stderr":process.stderr[-2000:]}
        if native["status"]=="ok" and not args.vad_only:native={"status":"ok","bytes":target.read_bytes().hex()}
        elif native["status"]=="error":native={key:native[key] for key in ("status","kind","message")}|{"target_exists":target.exists()}
        report["native"]=native
        report['native_decode_trace']=[json.loads(line[len('ASR_DIAGNOSTIC '):]) for line in process.stderr.splitlines() if line.startswith('ASR_DIAGNOSTIC ')]
        report["exact_match"]=native==outcomes[0]
        report["status"]="pass" if report["exact_match"] else "fail"
    output=args.output_dir/"asr-parity.json"
    output.write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding="utf-8")
    print(json.dumps({"status":report["status"],"report":str(output)},ensure_ascii=False))
    if report["status"]!="pass" and os.environ.get("GITHUB_ACTIONS")=="true":
        if not report["original_stable"]:
            detail="Original output changed between two seeded runs; comparison is blocked."
        else:
            expected=outcomes[0];actual=report["native"]
            if expected.get("bytes") is not None and actual.get("bytes") is not None:
                old=bytes.fromhex(expected["bytes"]);new=bytes.fromhex(actual["bytes"])
                position=next((i for i,(a,b) in enumerate(zip(old,new)) if a!=b),min(len(old),len(new)))
                detail=json.dumps({"first_different_byte":position,"expected":old[max(0,position-80):position+220].decode("utf-8","replace"),"actual":new[max(0,position-80):position+220].decode("utf-8","replace")},ensure_ascii=False)
            else:detail=json.dumps({"expected":expected,"actual":actual},ensure_ascii=False)
        message=f"{report['mode']} {args.audio.name}: {detail}"[:1800]
        message=message.replace("%","%25").replace("\r","%0D").replace("\n","%0A")
        print(f"::error title=ASR exact comparison failed::{message}")
    return 0 if report["status"]=="pass" else 1


if __name__=="__main__":sys.exit(main())
