"""Create synthetic Mandarin WAV fixtures using the open-source eSpeak NG voice.

No user's microphone or third-party person's recording is used. Requires the
espeak-ng command (Ubuntu: apt install espeak-ng). Output is 16 kHz mono PCM.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import wave


TEXT="你好，欢迎使用视频工作室。今天我们介绍厨房收纳用品。请检查字幕，保存项目，然后导出视频。"


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir",type=Path,required=True)
    args=parser.parse_args()
    args.output_dir.mkdir(parents=True,exist_ok=True)
    source=args.output_dir/"espeak-source.wav"
    subprocess.run(["espeak-ng","-v","cmn","-s","145","-w",str(source),TEXT],check=True)
    base=args.output_dir/"mandarin-short.wav"
    subprocess.run(["ffmpeg","-v","error","-y","-i",str(source),"-ac","1","-ar","16000","-c:a","pcm_s16le",str(base)],check=True)
    with wave.open(str(base),"rb") as reader:
        assert reader.getnchannels()==1 and reader.getsampwidth()==2 and reader.getframerate()==16000
        samples=reader.readframes(reader.getnframes())
    silence=b"\0\0"*16000
    fixtures={"mandarin-short.wav":samples,"mandarin-pauses.wav":silence+samples+silence*3+samples+silence,"mandarin-long.wav":(samples+silence*3)*4,"silence.wav":silence*5}
    manifest={"source":"eSpeak NG cmn voice, synthetic text authored for this test","text":TEXT,"espeak_version":subprocess.run(["espeak-ng","--version"],capture_output=True,text=True,check=True).stdout.strip(),"sample_rate":16000,"channels":1,"sample_format":"s16le","files":{}}
    for name,data in fixtures.items():
        path=args.output_dir/name
        with wave.open(str(path),"wb") as writer:
            writer.setnchannels(1);writer.setsampwidth(2);writer.setframerate(16000);writer.writeframes(data)
        manifest["files"][name]={"seconds":len(data)/32000,"sha256":hashlib.sha256(path.read_bytes()).hexdigest()}
    (args.output_dir/"manifest.json").write_text(json.dumps(manifest,ensure_ascii=False,indent=2),encoding="utf-8")
    print(json.dumps(manifest,ensure_ascii=False,indent=2))


if __name__=="__main__":main()
