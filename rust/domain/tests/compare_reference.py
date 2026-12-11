"""Recompute both original and Rust outputs; never copy expected answers to Rust.

Build `cargo build --manifest-path rust/domain/Cargo.toml --example oracle`, then
run with the original virtualenv and --binary <target>/debug/examples/oracle.
This supplements unit recording, not a substitute for rust-anything gate.
"""
from __future__ import annotations
import argparse
import csv
import importlib.util
import io
import json
from pathlib import Path
import random
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[3]
SPEC = importlib.util.spec_from_file_location('domain_reference', ROOT/'rust/reference/domain_oracle.py')
REFERENCE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(REFERENCE)
HEADER = ['campaign','video_id','platform','views','clicks','orders','commission']


def report(rows, limit=100000, headers=HEADER):
    stream=io.StringIO(newline='')
    writer=csv.writer(stream)
    writer.writerow(headers)
    writer.writerows(rows)
    return {'action':'report','value':{'text':stream.getvalue(),'limit':limit}}


def cases():
    rng=random.Random(20261210)
    yield {'action':'metrics','value':{'views':1000,'clicks':10,'orders':1,'commission':2.675}}
    yield report([])
    for prefix in ['\n','\r','\r\n','\ufeff\n']:
        case=report([['A','v','p',1,1,0,0]])
        case['value']['text']=prefix+case['value']['text']
        yield case
    for count in [1,2,3]:
        case=report([['A','v','p',1,1,0,0]])
        case['value']['text']='\ufeff'*count+case['value']['text']
        yield case
    yield report([['ignored','A','v','p',1,1,0,0]],headers=['\ufeff\ufeffextra']+HEADER)
    for coefficient in ['1','0','-0','12345','0.00001']:
        for exponent in [-9223372036854775807,-9223372036854775806,-9223372036854775781,9223372036854775806,999999999999999999,1000000000000000000,-999999999999999999,-1999999999999999997,-1999999999999999998,-1000027,-1000026,-1000025,1000000,999999]:
            yield report([['A','v','p',1,1,1,f'{coefficient}e{exponent}']])
    for commission in ['1e'+'9'*100,'0e'+'9'*100,'1e'+'9'*100+'x']:
        yield report([['A','v','p',1,1,1,commission]])
    for commission in ['0','-0','-0.00','0.005','2.675','1e-99999999','1e99999999','NaN','sNaN','NaNbad','sNaNbad','+-NaN','NaN123','sNaN123','Infinity','-Infinity','1_0.2_3','１.２３','bad','', '1000000000000000000.00000000001','0.0049999999999999999999999999999999','0.0050000000000000000000000000000001']:
        yield report([['Việt 中文','video','youtube',1000,10,1,commission]])
    yield report([['A','v','p',1,1,0,'1'],['A','v','p',1,1,0,'1']],limit=1)
    yield report([['A','v','p',1,1,0,'0.005'],['B','v','p',1,1,0,'0.005']])
    yield report([['A','v','p',1,1,0,'1.0000000000000000000000000005'],['A','v','p',0,0,0,'1e-99999999']])
    yield report([['A','v','p',1,1,0,'1'],['B','v','p',1,1,0,'1.0000000000000000000000000001']])
    yield report([['A','v','p',1,1,0]])
    yield report([['A','v']])
    yield report([],headers=['wrong'])
    yield report([['A'*131073,'v','p',1,1,0,0]])
    for invalid in ['a','1.0','1__0','-1','+١_٢','\x1c10\x1f','\u200b','\xa0x\xa0','\u2028x\u2028','\u0378','\ue000','\U000e0001']:
        yield report([['A','v','p',invalid,10,1,'0']])
    for _ in range(250):
        rows=[]
        for _ in range(rng.randrange(1,20)):
            clicks=rng.randrange(0,10**rng.randrange(1,25))
            commission=f'{rng.randrange(10**rng.randrange(1,40))}e-{rng.randrange(1,90)}'
            rows.append([rng.choice(['A','B','Việt 中文','quote,"','line\nline']), 'v','youtube', rng.randrange(0,10**rng.randrange(1,30)), clicks, rng.randrange(clicks+1),commission])
        yield report(rows)
    for value in ['', '\n', 'bad', '\ufeff1\n00:00:00,000 --> 00:00:01,000\nx', '²\n٠٠:٠٠:٠٠,٠٠٠ --> ٠٠:٠٠:٠١,٠٠٠\n 中文 ', '1\r\n00:00:01,000 --> 00:00:02,000\r\n Việt \r\n', '1\n00:00:00,000\x1c-->\x1f00:00:01,000\nx']:
        yield {'action':'srt_parse','value':value}
    for _ in range(300):
        captions=[]
        for _ in range(rng.randrange(1,6)):
            start,end=sorted([rng.randrange(0,59000),rng.randrange(0,59000)])
            stamp=lambda ms:f'00:00:{ms//1000:02},{ms%1000:03}'
            captions.append({'start_end':f'{stamp(start)} --> {stamp(end)}','text':rng.choice(['Tiếng Việt 中文','word '*30,'line\nsecond\nthird','a\u2028b',''])})
        yield {'action':'qc','value':{'captions':captions,'max_chars':rng.randrange(10,101),'max_cps':rng.uniform(5,50)}}
        text='\n\n'.join(f'{i}\n{c["start_end"]}\n{c["text"]}' for i,c in enumerate(captions,1))+'\n'
        yield {'action':'trim','value':{'text':text,'start':rng.choice([0.0005,1.0015,rng.random()*40]),'end':rng.choice([None,10.0005,50.0])}}
    yield {'action':'trim','value':{'text':'\ufeff1\n00:00:00,000 --> 00:00:01,000\nx','start':0,'end':None}}
    for text in ['1\r00:00:00,000 --> 00:00:01,000\rTiếng Việt\r中文\r','\ufeff1\r00:00:00,000 --> 00:00:01,000\rx\r','1\r\n00:00:00,000 --> 00:00:01,000\rtext\r\n','\ufeff\ufeff1\r00:00:00,000 --> 00:00:01,000\rx\r']:
        yield {'action':'trim','value':{'text':text,'start':0,'end':None}}
    for timing in [' 00:00:00,000 --> 00:00:01,000','00:00:00,000 --> 00:00:01,000 ','00:00:00,000\x1c-->\x1f00:00:01,000','00:00:00,000 --> 00:00:00,000','00:99:00,000 --> 01:00:00,000','bad']:
        yield {'action':'qc','value':{'captions':[{'start_end':timing,'text':'x'}],'max_chars':42,'max_cps':20}}
    for value in [{}, {' 中 ':' đầu ','中':'cuối'}, {'😀':'Việt'}, {'a':' '*5}, {'a':False}, {'a'*81:'x'}, {'a':'b'*121}, [], None, {'\x1ca':'\x1fb'}]:
        yield {'action':'glossary','value':value}
    for value in [{}, {'position':'center','background':'#000000','foreground':'#abcdef','font_size':90}, {'font_size':17}, {'background':'red'}, {'position':'wrong'}]:
        yield {'action':'cta','value':value}
    for body,expected in [([],[]),([{'postId':' p ','integration':' a '}],[' a ']),([{'postId':'p','integration':'a'},None],['a']),([{'postId':'p','integration':'a'},{'postId':'p','integration':'b'}],['a','b']),({},['a'])]:
        yield {'action':'postiz','value':{'body':body,'expected':expected}}


def original(case):
    try:
        return {'ok':REFERENCE.domain(case['action'],case['value'])}
    except Exception as error:
        cls=type(error)
        kind=cls.__name__ if cls.__module__=='builtins' else f'{cls.__module__}.{cls.__name__}'
        return {'error':{'kind':kind,'message':str(error)}}


def normalized(value):
    if isinstance(value,float):
        return ('float',struct.pack('d',value).hex())
    if isinstance(value,dict):
        return [(k,normalized(v)) for k,v in value.items()]
    if isinstance(value,list):
        return [normalized(v) for v in value]
    return (type(value).__name__,value)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary',required=True,type=Path)
    parser.add_argument('--failures',type=Path)
    args=parser.parse_args()
    inputs=list(cases())
    result=subprocess.run([str(args.binary)],input=''.join(json.dumps(case,ensure_ascii=False)+'\n' for case in inputs),text=True,capture_output=True,check=True)
    actual=[json.loads(line) for line in result.stdout.split("\n") if line]
    assert len(actual)==len(inputs),(len(actual),len(inputs))
    failures=[]
    for index,(case,after) in enumerate(zip(inputs,actual),1):
        before=original(case)
        assert normalized(before)==normalized(original(case)),f'Original changed on case {index}'
        if normalized(before)!=normalized(after):
            failures.append({'case':index,'input':case,'original':before,'rust':after})
    for failure in failures[:8]:
        print(json.dumps(failure,ensure_ascii=False)[:2000])
    if args.failures:
        args.failures.write_text(json.dumps(failures,ensure_ascii=False,indent=2),encoding='utf-8')
    print(f'{len(inputs)-len(failures)}/{len(inputs)} fresh cases matched; {len(failures)} differences.')
    raise SystemExit(bool(failures))


if __name__=='__main__':
    main()
