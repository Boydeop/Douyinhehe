use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
#[test]
fn geometry_layout_and_commands_match_unchanged_python_recordings() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("../reference/media/geometry-layout-cases.jsonl");
    let raw = fs::read_to_string(path).unwrap();
    let cases = raw
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(cases.len(), 244);
    let mut child = Command::new(env!("CARGO_BIN_EXE_media_oracle"))
        .env(
            "DOUYINHEHE_FONT",
            root.join("../reference/media/fonts/DejaVuSans.ttf"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let inputs = cases
        .iter()
        .map(|c| c["input"].to_string() + "\n")
        .collect::<String>();
    let mut input = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        input.write_all(inputs.as_bytes()).unwrap();
    });
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(output.status.success());
    let results = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), cases.len());
    for (index, (mut case, result)) in cases.into_iter().zip(results).enumerate() {
        let input = case.as_object_mut().unwrap().remove("input").unwrap();
        assert_eq!(case, result, "recorded case {}: {}", index + 1, input);
    }
}
