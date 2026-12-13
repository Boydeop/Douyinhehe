//! Generic native-command counterpart of scripts/ci_check.py.
use anyhow::{Context, Result};
use std::{
    ffi::OsString,
    io::{Read, Write},
    process::{Command, Stdio},
};

pub fn annotations(output: &str) -> Vec<String> {
    let characters: Vec<_> = output.chars().collect();
    characters[characters.len().saturating_sub(12_000)..]
        .chunks(4_000)
        .map(|chunk| {
            let text: String = chunk.iter().collect();
            format!(
                "::error title=Native check failure::{}",
                text.replace('%', "%25")
                    .replace('\r', "%0D")
                    .replace('\n', "%0A")
            )
        })
        .collect()
}

pub fn run(command: &[OsString]) -> Result<i32> {
    let (program, arguments) = command
        .split_first()
        .context("Usage: ci_check <command> [arguments...]")?;
    let (mut reader, writer) = os_pipe::pipe()?;
    let mut child = Command::new(program)
        .args(arguments)
        .stdout(Stdio::from(writer.try_clone()?))
        .stderr(Stdio::from(writer))
        .spawn()
        .with_context(|| format!("Start check {}", program.to_string_lossy()))?;
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    let status = child.wait()?;
    let output = String::from_utf8_lossy(&bytes);
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{output}")?;
    if !status.success() {
        for annotation in annotations(&output) {
            writeln!(stdout, "{annotation}")?;
        }
    }
    Ok(status.code().unwrap_or(1))
}
