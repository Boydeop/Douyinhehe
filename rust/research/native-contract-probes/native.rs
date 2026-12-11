use douyin_integrations::*;
use douyin_integrations::submissions::*;
use serde_json::{Value,json};
use std::sync::{Arc,Mutex};
struct Store(Mutex<Vec<Value>>);
impl SubmissionStore for Store {
 fn begin_submission(&self,_:&str,_:&Value)->Result<(Value,bool)>{Ok((json!({"id":"s","owner_token":"t"}),true))}
 fn heartbeat_submission(&self,_:&str,_:&str)->Result<bool>{Ok(true)}
 fn update_submission(&self,_:&str,status:&str,r:&Value,_:&str,_:&str)->Result<()>{
 self.0.lock().unwrap().push(json!({"status":status,"receipt":r}));
 if status=="accepted"{Err(Error::new(ErrorKind::Io,"database is locked"))}else{Ok(())}
 }
}
struct Transport;
impl HttpTransport for Transport{fn send(&self,r:HttpRequest)->Result<HttpResponse>{Ok(HttpResponse{status:200,body:serde_json::to_vec(&if r.url.ends_with("/upload"){json!({"id":"m","path":"p"})}else{json!([{"postId":"remote-p","integration":"a"}])}).unwrap()})}}
fn main(){
 if std::env::args().any(|v|v=="media"){media();return;}
 let file=std::path::Path::new("/tmp/native-review-probe/source.mp4");std::fs::write(file,b"video").unwrap();
 let request=PublishRequest::capture(json!({"path":file,"sha256":"fake"}),chrono::Utc::now()+chrono::Duration::days(1),&[json!({"id":"a","provider":"youtube","settings":{"__type":"youtube"}})],"caption","https://review.test").unwrap();
 let store=Arc::new(Store(Mutex::new(vec![])));let client=PostizClient::with_transport("fake","https://review.test",Arc::new(Transport)).unwrap();
 let result=submit_request(store.clone(),&client,&request,&CancelToken::new(),&mut||Ok(()));
 println!("{}",json!({"error":result.unwrap_err().message,"writes":*store.0.lock().unwrap()}));
}

fn media(){
 use douyin_media::{EditPreset,MediaContext};
 use douyin_media::render::render_video;
 let root=std::path::Path::new("/tmp/native-review-probe/media");std::fs::create_dir_all(root).unwrap();
 let source=root.join("source.mp4");let target=root.join("existing.mp4");
 let out=std::process::Command::new("ffmpeg").args(["-hide_banner","-loglevel","error","-y","-f","lavfi","-i","color=c=blue:s=360x640:r=12:d=0.5","-c:v","mpeg4"]).arg(&source).output().unwrap();assert!(out.status.success());
 std::fs::write(&target,b"existing sentinel").unwrap();let before=std::fs::read(&source).unwrap();
 let preset=EditPreset{width:360,height:640,..EditPreset::default()};let mut ctx=MediaContext::discover().unwrap();ctx.threads=1;
 let same=render_video(&ctx,&source,&source,&preset,None).unwrap_err();
 let exists=render_video(&ctx,&source,&target,&preset,None).unwrap_err();
 assert_eq!(std::fs::read(&source).unwrap(),before);assert_eq!(std::fs::read(&target).unwrap(),b"existing sentinel");
 ctx.cancel.cancel();let chosen=root.join("cancelled.mp4");let cancelled=render_video(&ctx,&source,&chosen,&preset,None).unwrap_err();assert!(!chosen.exists());
 println!("{}",json!({"same_source":same.kind,"existing_output":exists.kind,"cancelled":cancelled.kind,"source_intact":true,"existing_intact":true}));
}
