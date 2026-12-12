#[path="/workspace/scratch/glossary-json-research/src/preflight.rs"]
mod prefix;
use std::io::{self,BufRead};
fn main(){for line in io::stdin().lock().lines(){let line=line.unwrap();let bytes:Vec<u8>=line.as_bytes().chunks(2).map(|b|u8::from_str_radix(std::str::from_utf8(b).unwrap(),16).unwrap()).collect();let text=String::from_utf8(bytes).unwrap();println!("{}",prefix::entry_error(&text).unwrap_or_else(||"<delegate>".into()));}}
