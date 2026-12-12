use std::path::Path; type Result<T>=std::result::Result<T,Box<dyn std::error::Error>>; fn error(e: impl std::fmt::Display)->Box<dyn std::error::Error>{e.to_string().into()}
fn load_model_vocabulary(folder: &Path) -> Result<Vec<String>> {
    let json = folder.join("vocabulary.json");
    let mut vocabulary: Vec<String> = if json.is_file() {
        serde_json::from_slice(&std::fs::read(json)?).map_err(error)?
    } else {
        let text = std::fs::read_to_string(folder.join("vocabulary.txt"))?;
        let mut rows: Vec<String> = text.split_terminator('\n').map(str::to_owned).collect();
        // Match Vocabulary::from_text_file: remove CR only when every line has
        // it, because an individual token may legitimately end with a CR.
        if rows.iter().all(|row| row.ends_with('\r')) {
            for row in &mut rows {
                row.pop();
            }
        }
        rows
    };
    // Whisper's VocabularyInfo names EOT as its unknown token; CTranslate2
    // appends the unknown token only if it is absent from the supplied file.
    if !vocabulary.iter().any(|token| token == "<|endoftext|>") {
        vocabulary.push("<|endoftext|>".into());
    }
    Ok(vocabulary)
}
fn main(){match load_model_vocabulary(Path::new(&std::env::args().nth(1).unwrap())) {Ok(tokens)=>println!("{}",serde_json::json!({"tokens":tokens})),Err(e)=>{println!("{}",serde_json::json!({"error":e.to_string()}));std::process::exit(1);}}}
