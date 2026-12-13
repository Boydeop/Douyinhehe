//! Test-only JSONL boundary. Neither the library nor the application launches Python.
use douyin_domain::{DomainError, metrics};
use serde_json::{Value, json};
use std::io::{self, BufRead};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        let value = request.get("value").ok_or("missing value")?;
        let result = match request["mode"].as_str() {
            Some("plain") => metrics::as_dict(value),
            Some("transport") => metrics::from_python_transport(value),
            _ => return Err("unknown shadow mode".into()),
        };
        let answer = match result {
            Ok(value) => json!({"ok":value}),
            Err(DomainError { kind, message }) => json!({"error":{"kind":kind,"message":message}}),
        };
        println!("{}", serde_json::to_string(&answer)?);
    }
    Ok(())
}
