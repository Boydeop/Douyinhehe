"""Diagnostic only: compare compiled native math kernels to installed NumPy bits."""
import argparse
import ctypes
import hashlib
import json
from pathlib import Path
import numpy as np


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--library',type=Path,required=True)
    parser.add_argument('--openblas',type=Path)
    parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args()
    native=ctypes.CDLL(str(args.library.resolve()))
    log=native.native_log10f16
    log.argtypes=[ctypes.c_void_p,ctypes.c_void_p,ctypes.c_size_t]
    values=np.exp(np.random.default_rng(421).uniform(np.log(1e-10),np.log(1e4),size=200003)).astype('f4')
    expected=np.log10(values);actual=np.empty_like(values)
    log(values.ctypes.data,actual.ctypes.data,values.size)
    report={'schema':'douyinhehe/asr-native-math-result@1','diagnostic_only':True,'numpy_version':np.__version__,
        'logarithm':{'cells':values.size,'different_bits':int(np.count_nonzero(expected.view('u4')!=actual.view('u4'))),
            'maximum_absolute_difference':float(np.max(np.abs(expected-actual)))},
        'probe_library_sha256':hashlib.sha256(args.library.read_bytes()).hexdigest()}
    if args.openblas:
        blas=ctypes.CDLL(str(args.openblas.resolve()));gemm=blas.scipy_cblas_sgemm64_
        integer=ctypes.c_int64;pointer=ctypes.c_void_p
        gemm.argtypes=[ctypes.c_int,ctypes.c_int,ctypes.c_int,integer,integer,integer,ctypes.c_float,pointer,integer,pointer,integer,ctypes.c_float,pointer,integer]
        random=np.random.default_rng(422)
        left=np.ascontiguousarray(random.random((80,201),dtype='f4'))
        right=np.asfortranarray(random.random((201,3942),dtype='f4'))
        actual=np.empty((80,3942),dtype='f4')
        gemm(101,111,112,80,3942,201,1,left.ctypes.data,201,right.ctypes.data,201,0,actual.ctypes.data,3942)
        expected=left@right
        report['matrix']={'shape':list(actual.shape),'different_bits':int(np.count_nonzero(expected.view('u4')!=actual.view('u4'))),
            'maximum_absolute_difference':float(np.max(np.abs(expected-actual))),'library_sha256':hashlib.sha256(args.openblas.read_bytes()).hexdigest()}
    args.output.write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report))


if __name__=='__main__':main()
