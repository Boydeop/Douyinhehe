"""Fresh exact NumPy dispatch/strides/tails/special-value comparison, no tolerance."""
import argparse,json,os,subprocess,tempfile
from pathlib import Path

def worker(args):
    import numpy as np
    from compare_features import run
    dispatch_cases=[];rng=np.random.default_rng(12341)
    with tempfile.TemporaryDirectory(prefix='asr-math-kernels-') as temp:
        temp=Path(temp);config=temp/'config.json';config.write_text('{}')
        for mode in ['log','abs']:
            for length in list(range(34))+[47,65,257,200003]:
                stride=[0,1,-1,3,-3][length%5] if length<1000 else 1
                size=max(1,1+(length-1)*abs(stride));offset=(length-1)*abs(stride) if stride<0 and length else 0
                if mode=='log':
                    data=np.exp(rng.uniform(-23,20,size=size)).astype('f4')
                    special=np.array([0.,-0.,1.,np.inf,-1.,np.nan],dtype='f4');data[:min(size,6)]=special[:min(size,6)]
                    view=np.ndarray((length,),dtype='f4',buffer=data,offset=offset*4,strides=(stride*4,))
                    with np.errstate(all='ignore'):expected=np.log10(view)
                else:
                    data=(rng.standard_normal((size,2))*np.exp(rng.uniform(-50,50,size=(size,1)))).astype('f4')
                    special=np.array([[0.,-0.],[-0.,0.],[1.,1.],[np.inf,np.nan],[np.nan,np.inf],[np.nan,0.]],dtype='f4');data[:min(size,6)]=special[:min(size,6)]
                    view=np.ndarray((length,),dtype='c8',buffer=data,offset=offset*8,strides=(stride*8,))
                    with np.errstate(all='ignore'):expected=np.abs(view)
                data.tofile(temp/'input.bin');metadata=run(args.binary,mode,temp/'output.bin',config,input=temp/'input.bin',offset=offset,stride=stride,count=length)
                actual=np.fromfile(temp/'output.bin',dtype='<f4');bad=int(np.count_nonzero(expected.view('u4')!=actual.view('u4')))
                dispatch_cases.append({'mode':mode,'length':length,'stride':stride,'different_bits':bad,'dispatch':metadata['dispatch']})
    return {'disabled':os.environ.get('NPY_DISABLE_CPU_FEATURES',''),'cases':dispatch_cases,'passed':all(c['different_bits']==0 for c in dispatch_cases)}

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,required=True);p.add_argument('--output',type=Path,required=True);p.add_argument('--worker',action='store_true');a=p.parse_args()
    a.output.unlink(missing_ok=True)
    if a.worker:result=worker(a)
    else:
        result={'groups':[]}
        for disabled in ['', 'X86_V4','X86_V3,X86_V4','X86_V3','AVX512F']:
            target=a.output.with_name(a.output.stem+'-'+(disabled.replace(',','_') or 'default')+'.json')
            target.unlink(missing_ok=True)
            child=subprocess.run([os.sys.executable,__file__,'--worker','--binary',str(a.binary.resolve()),'--output',str(target)],env=os.environ|{'NPY_DISABLE_CPU_FEATURES':disabled},check=False)
            if child.returncode:raise RuntimeError(f'Kernel child failed with status {child.returncode}; no stale report is accepted')
            if not target.exists():raise RuntimeError('Kernel child failed before report')
            group=json.loads(target.read_text());result['groups'].append(group)
            print(disabled or 'default',group['passed'],[(c['mode'],c['length'],c['stride'],c['different_bits']) for c in group['cases'] if c['different_bits']],flush=True)
        result['passed']=all(g['passed'] for g in result['groups'])
    a.output.parent.mkdir(parents=True,exist_ok=True);a.output.write_text(json.dumps(result,indent=2)+'\n');return 0 if result['passed'] else 1
if __name__=='__main__':raise SystemExit(main())
