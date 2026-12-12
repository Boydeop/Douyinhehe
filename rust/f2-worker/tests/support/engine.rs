use std::{ffi::OsString, path::PathBuf};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let Some(log) = std::env::var_os("F2_FIXTURE_LOG") {
        std::fs::write(
            log,
            serde_json::to_vec(&args.iter().map(|v| v.to_string_lossy()).collect::<Vec<_>>())?,
        )?;
    }
    if let Some(file) = std::env::var_os("F2_FIXTURE_STARTED") {
        std::fs::write(file, std::process::id().to_string())?;
        std::thread::sleep(std::time::Duration::from_secs(300));
    }
    if args == ["dy", "--help"] {
        return Ok(());
    }
    if let Some(code) = std::env::var_os("F2_FIXTURE_FAIL") {
        std::process::exit(code.to_string_lossy().parse()?);
    }
    let path = args
        .windows(2)
        .find(|pair| pair[0] == "--path")
        .map(|pair| PathBuf::from(&pair[1]))
        .ok_or("missing path")?;
    std::fs::create_dir_all(path.join("频道"))?;
    std::fs::write(path.join("频道/视频.mp4"), vec![7; 2048])?;
    std::fs::write(path.join("incomplete.mp4"), vec![0; 100])?;
    println!("provider output inherited");
    Ok(())
}
