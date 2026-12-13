use douyin_asr_math::{BlasAsset,Dispatch,FeatureConfig,MathError,NativeBlas,LINUX_X86_64_OPENBLAS_SHA256,extract};
use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
fn cancelled()->MathError {MathError{kind:"CancelledError".into(),message:"review cancellation sentinel".into()}}
fn assert_cancel(error:MathError){assert_eq!(error.kind,"CancelledError");assert_eq!(error.message,"review cancellation sentinel");}
fn main(){
 let asset=BlasAsset{path:"/workspace/Douyinhehe/.venv/lib/python3.12/site-packages/numpy.libs/libscipy_openblas64_-4b78795a.so".into(),sha256:LINUX_X86_64_OPENBLAS_SHA256.into()};
 let calls=AtomicUsize::new(0);
 assert_cancel(NativeBlas::load(asset.clone(),&||{if calls.fetch_add(1,Ordering::SeqCst)==1{Err(cancelled())}else{Ok(())}}).err().unwrap());
 assert_eq!(calls.load(Ordering::SeqCst),2);
 let blas=Arc::new(NativeBlas::load(asset,&||Ok(())).unwrap());let dispatch=Dispatch::detect().unwrap();let cfg=FeatureConfig::default();
 for stop in 1..=5 {let calls=AtomicUsize::new(0);assert_cancel(extract(&[0.1],&cfg,&blas,&dispatch,&||{if calls.fetch_add(1,Ordering::SeqCst)+1==stop{Err(cancelled())}else{Ok(())}}).err().unwrap());}
 for (rows,inner,columns) in [(usize::MAX,0,0),(0,0,usize::MAX),(0,usize::MAX,0)] {assert!(blas.mel_product(&[],&[],rows,inner,columns).unwrap().is_empty());}
 assert_eq!(blas.mel_product(&[],&[],2,0,3).unwrap().iter().map(|v|v.to_bits()).collect::<Vec<_>>(),vec![0;6]);
 assert!(blas.mel_product(&[1.],&[2.],2,2,2).is_err());
 let left=Arc::new((0..8*201).map(|i|((i%11)as f32-5.)*0.1).collect::<Vec<_>>());let right=Arc::new((0..201*16).map(|i|((i%7)as f32-3.)*0.05).collect::<Vec<_>>());
 let want=Arc::new(blas.mel_product(&left,&right,8,201,16).unwrap().iter().map(|v|v.to_bits()).collect::<Vec<_>>());
 std::thread::scope(|scope|{for _ in 0..8 {let blas=blas.clone();let left=left.clone();let right=right.clone();let want=want.clone();scope.spawn(move||{for _ in 0..20 {assert_eq!(blas.mel_product(&left,&right,8,201,16).unwrap().iter().map(|v|v.to_bits()).collect::<Vec<_>>(),*want);}});}});
 assert!(left.iter().enumerate().all(|(i,v)|v.to_bits()==(((i%11)as f32-5.)*0.1).to_bits()));
 assert!(right.iter().enumerate().all(|(i,v)|v.to_bits()==(((i%7)as f32-3.)*0.05).to_bits()));
 println!("{}",serde_json::json!({"load_cancel_during_hash":true,"extract_cancellation_sites":5,"zero_and_huge_zero_shapes":true,"shape_rejection":true,"concurrent_threads":8,"concurrent_calls":160,"outputs_match_serial_bits":true,"inputs_unchanged":true,"blas_config":blas.config,"blas_core":blas.core}));
}
