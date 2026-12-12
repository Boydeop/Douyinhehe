"""Controlled frontend diagnosis, never a product implementation or tolerance gate.

Uses the unchanged original's PCM/VAD/FFT and varies only absolute-value,
matrix accumulation and logarithm arithmetic. Compare exact float32 bits to
the original and a separately emitted native features tensor.
"""
import argparse
import ctypes
import ctypes.util
import hashlib
import importlib.metadata
import inspect
import json
from pathlib import Path


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('audio','vad-model','native-features','output'):
        parser.add_argument('--'+name,required=True,type=Path)
    parser.add_argument('--model-dir',type=Path)
    args=parser.parse_args()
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
    native=np.fromfile(args.native_features,dtype='<f4').reshape(expected.shape)
    window=np.hanning(extractor.n_fft+1)[:-1].astype('f4')
    spectrum=extractor.stft(np.pad(speech,(0,160)),extractor.n_fft,extractor.hop_length,window=window,return_complex=True).astype('c8')[...,:-1]
    library=ctypes.util.find_library('m')
    if not library:raise RuntimeError('This diagnostic requires an explicit platform C libm exposing hypotf/log10f')
    libm=ctypes.CDLL(library)
    libm.hypotf.argtypes=[ctypes.c_float,ctypes.c_float];libm.hypotf.restype=ctypes.c_float
    libm.log10f.argtypes=[ctypes.c_float];libm.log10f.restype=ctypes.c_float
    absolute=np.abs(spectrum)
    scalar=np.fromiter((libm.hypotf(float(value.real),float(value.imag)) for value in spectrum.flat),dtype='f4').reshape(spectrum.shape)
    real=np.abs(spectrum.real);imaginary=np.abs(spectrum.imag)
    larger=np.maximum(real,imaginary);smaller=np.minimum(real,imaginary)
    ratio=np.divide(smaller,larger,out=np.zeros_like(smaller),where=larger!=0)
    # f64 holds a product of two f32 mantissas and addition of one exactly
    # enough to emulate the single rounded f32 FMA used by this finite signal.
    simd_formula=np.sqrt((ratio.astype('f8')**2+1).astype('f4'))*larger
    def different(a,b):return int((a.view('u4')!=b.view('u4')).sum())
    def normalize(matrix,scalar_log):
        clipped=np.maximum(matrix,1e-10)
        logs=np.fromiter((libm.log10f(float(value)) for value in clipped.flat),dtype='f4').reshape(clipped.shape) if scalar_log else np.log10(clipped)
        return (np.maximum(logs,logs.max()-8)+4)/4
    stages=[]
    for absolute_name,magnitudes in (('numpy-simd',absolute**2),('libm-hypotf',scalar**2)):
        sequential=np.zeros((extractor.mel_filters.shape[0],magnitudes.shape[1]),dtype='f4')
        for bin_index in range(magnitudes.shape[0]):
            sequential+=extractor.mel_filters[:,bin_index:bin_index+1]*magnitudes[bin_index:bin_index+1,:]
        for matrix_name,matrix in (('numpy-blas',extractor.mel_filters@magnitudes),('sequential-f32',sequential)):
            for scalar_log in (False,True):
                result=normalize(matrix,scalar_log)
                stages.append({'absolute':absolute_name,'matrix':matrix_name,'logarithm':'libm-log10f' if scalar_log else 'numpy-dispatched',
                    'different_from_original':different(result,expected),'different_from_native':different(result,native),
                    'maximum_absolute_difference_from_native':float(np.max(np.abs(result-native)))})
    native_window=np.array([.5-.5*__import__('math').cos(2*__import__('math').pi*i/extractor.n_fft) for i in range(extractor.n_fft)],dtype='f4')
    report={'schema':'douyinhehe/asr-frontend-stages@1','diagnostic_only':True,'tolerance':None,
        'packages':{name:importlib.metadata.version(name) for name in ('faster-whisper','ctranslate2','av','onnxruntime','numpy')},
        'audio_sha256':digest(args.audio),'vad_sha256':digest(args.vad_model),'native_features_sha256':digest(args.native_features),
        'original_features_sha256':hashlib.sha256(expected.tobytes()).hexdigest(),'probe_sha256':digest(__file__),
        'shape':list(expected.shape),'cells':int(expected.size),'speech_chunks':chunks,'config':config,'libm':library,
        'numpy_build':np.show_config(mode='dicts'),'hann_window_different_bits':different(window,native_window),
        'absolute_cells':int(spectrum.size),'libm_absolute_different_bits':different(absolute,scalar),
        'numpy_simd_formula_different_bits':different(absolute,simd_formula),'stages':stages,
        'primary_sources':[
            'https://github.com/SYSTRAN/faster-whisper/blob/v1.2.1/faster_whisper/feature_extractor.py',
            'https://github.com/numpy/numpy/blob/v2.5.5/numpy/_core/src/umath/loops_unary_complex.dispatch.c.src',
            'https://github.com/numpy/numpy/blob/v2.5.5/numpy/_core/src/umath/loops_umath_fp.dispatch.c.src']}
    args.output.parent.mkdir(parents=True,exist_ok=True)
    args.output.write_text(json.dumps(report,ensure_ascii=False,indent=2,default=str))
    print(json.dumps({'report':str(args.output),'shape':report['shape'],'stages':stages},ensure_ascii=False))


if __name__=='__main__':main()
