//! Controlled external-engine fixture used only by the `test-fixtures` test feature.
use std::{env, fs, path::PathBuf};
fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args == ["--doctor"] {
        println!("F2 fixture ready");
        return;
    }
    if args == ["--version"] {
        println!("2026.12.10");
        return;
    }
    let get = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let f2 = get("--mode").is_some();
    let raw = if f2 {
        get("--url").unwrap_or_default()
    } else {
        args.last().cloned().unwrap_or_default()
    };
    if f2 && raw.contains("denied") {
        eprintln!("403 forbidden login; do not fallback");
        std::process::exit(1)
    }
    if f2 && raw.contains("unsupported") {
        eprintln!("unsupported URL");
        std::process::exit(1)
    }
    let url = url::Url::parse(&raw).unwrap();
    let fixture = url
        .query_pairs()
        .find(|(k, _)| k == "fixture")
        .map(|(_, v)| PathBuf::from(v.into_owned()))
        .unwrap();
    let root = PathBuf::from(get(if f2 { "--path" } else { "--paths" }).unwrap());
    fs::create_dir_all(&root).unwrap();
    let target = root.join(if f2 { "f2.mp4" } else { "fallback.mp4" });
    fs::copy(fixture, &target).unwrap();
    if f2 {
        let result = PathBuf::from(get("--result-file").unwrap());
        let file = if raw.contains("escape") {
            serde_json::json!("../outside.mp4")
        } else {
            serde_json::json!("f2.mp4")
        };
        fs::write(
            result,
            serde_json::json!({"version":1,"files":[file]}).to_string(),
        )
        .unwrap();
    } else {
        println!("{}", target.display())
    }
}
