//! Native CLI orchestration; no original application modules are executed here.
use std::{ffi::OsString, process::ExitCode, time::Duration};

use anyhow::{Result, bail};
use douyin_media::{EditPreset, MaskRegion, MediaContext, probe_video, render_video};
use douyin_runtime::{CancelToken, ProcessSpec, run_process};
use douyin_storage::{Store, user_data_dir};

const VERSION: &str = "3.8.1rc1";
const USAGE: &str = "usage: DouyinhehePro [-h] [--self-test] [--ui-smoke-test] [--ocr-self-test]\n                     [--render-self-test] [--version] [--doctor]\n";
const FLAGS: &[&str] = &[
    "--help",
    "--self-test",
    "--ui-smoke-test",
    "--ocr-self-test",
    "--render-self-test",
    "--version",
    "--doctor",
];
const HELP: &str = "\noptions:\n  -h, --help          show this help message and exit\n  --self-test         Check packaged dependencies, then exit\n  --ui-smoke-test     Construct UI and check navigation offscreen\n  --ocr-self-test     Run bundled OCR offline inference test\n  --render-self-test  Render one synthetic clip using bundled FFmpeg\n  --version           Print application version\n  --doctor            Check downloader and local video tools\n";

#[derive(Debug, PartialEq)]
enum Action {
    Help,
    Version,
    SelfTest,
    Render,
    Ocr,
    Ui,
    Doctor,
    Launch,
}

fn python_repr(value: &str) -> String {
    use unicode_general_category::{GeneralCategory, get_general_category};
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut output = String::from(quote);
    for ch in value.chars() {
        match ch {
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            ch if ch == quote => {
                output.push('\\');
                output.push(ch);
            }
            ch if ch != ' '
                && matches!(
                    get_general_category(ch),
                    GeneralCategory::Control
                        | GeneralCategory::Format
                        | GeneralCategory::PrivateUse
                        | GeneralCategory::Unassigned
                        | GeneralCategory::LineSeparator
                        | GeneralCategory::ParagraphSeparator
                        | GeneralCategory::SpaceSeparator
                ) =>
            {
                let code = u32::from(ch);
                if code <= 0xff {
                    output.push_str(&format!("\\x{code:02x}"));
                } else if code <= 0xffff {
                    output.push_str(&format!("\\u{code:04x}"));
                } else {
                    output.push_str(&format!("\\U{code:08x}"));
                }
            }
            ch => output.push(ch),
        }
    }
    output.push(quote);
    output
}

fn parse(args: &[OsString]) -> std::result::Result<Action, String> {
    let mut selected = [false; 7];
    let mut unknown = Vec::new();
    let mut positional = false;
    for arg in args {
        let arg = arg.to_string_lossy();
        if !positional && arg == "--" {
            positional = true;
            unknown.push(arg.into_owned());
            continue;
        }
        if !positional && arg.starts_with("-h") && !arg.starts_with("--") {
            if let Some(value) = arg.strip_prefix("-h=") {
                return Err(format!(
                    "argument -h/--help: ignored explicit argument {}",
                    python_repr(value)
                ));
            }
            return Ok(Action::Help);
        }
        if !positional && arg.starts_with("--") {
            let (name, value) = arg
                .split_once('=')
                .map_or((arg.as_ref(), None), |(a, b)| (a, Some(b)));
            let matches: Vec<_> = FLAGS
                .iter()
                .enumerate()
                .filter(|(_, flag)| flag.starts_with(name))
                .collect();
            if matches.len() > 1 {
                return Err(format!(
                    "ambiguous option: {arg} could match {}",
                    matches
                        .iter()
                        .map(|(_, flag)| **flag)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if let Some((index, flag)) = matches.first() {
                if let Some(value) = value {
                    return Err(format!(
                        "argument {}: ignored explicit argument {}",
                        if *index == 0 { "-h/--help" } else { flag },
                        python_repr(value)
                    ));
                }
                if *index == 0 {
                    return Ok(Action::Help);
                }
                selected[*index] = true;
                continue;
            }
        }
        unknown.push(arg.into_owned());
    }
    if !unknown.is_empty() {
        return Err(format!("unrecognized arguments: {}", unknown.join(" ")));
    }
    for (index, action) in [
        (5, Action::Version),
        (1, Action::SelfTest),
        (4, Action::Render),
        (3, Action::Ocr),
        (2, Action::Ui),
        (6, Action::Doctor),
    ] {
        if selected[index] {
            return Ok(action);
        }
    }
    Ok(Action::Launch)
}

pub fn dispatch() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let action = match parse(&args) {
        Ok(action) => action,
        Err(message) => {
            eprintln!("{USAGE}DouyinhehePro: error: {message}");
            return ExitCode::from(2);
        }
    };
    match action {
        Action::Help => {
            print!("{USAGE}{HELP}");
            ExitCode::SUCCESS
        }
        Action::Version => {
            println!("{VERSION}");
            ExitCode::SUCCESS
        }
        action => match execute(action) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error:#}");
                ExitCode::FAILURE
            }
        },
    }
}

fn execute(action: Action) -> Result<()> {
    match action {
        Action::SelfTest => self_test(),
        Action::Render => packaged_render_smoke_test(),
        Action::Ui => {
            if std::env::var_os("UI_AUDIT_SCREENSHOTS").is_some() {
                douyin_desktop::native_smoke_test()
            } else {
                douyin_desktop::smoke_test()
            }
        }
        Action::Launch => douyin_desktop::run(),
        Action::Ocr => ocr_self_test(),
        Action::Doctor => doctor(),
        Action::Help | Action::Version => Ok(()),
    }
}

pub fn self_test() -> Result<()> {
    for name in ["ffmpeg", "ffprobe"] {
        let program = douyin_media::render::find_binary(name)?;
        let output = run_process(
            &ProcessSpec {
                program,
                args: vec!["-version".into()],
                stdin: None,
                timeout: Duration::from_secs(15),
                max_capture: 1024 * 1024,
            },
            &CancelToken::new(),
            None,
        )?;
        if output.status != 0 {
            bail!("{name} failed in the portable application");
        }
    }
    Store::open(user_data_dir().join("diagnostics.sqlite3"))?;
    Ok(())
}

pub fn packaged_render_smoke_test() -> Result<()> {
    let ffmpeg = douyin_media::render::find_binary("ffmpeg")?;
    let cancel = CancelToken::new();
    let folder = tempfile::Builder::new()
        .prefix("douyinhehe-studio-smoke-")
        .tempdir()?;
    let source = folder.path().join("original.mp4");
    let output = folder.path().join("edited.mp4");
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=360x640:r=12:d=1",
        "-t",
        "1",
        "-c:v",
        "mpeg4",
    ]
    .into_iter()
    .map(OsString::from)
    .chain([source.clone().into_os_string()])
    .collect();
    let created = run_process(
        &ProcessSpec {
            program: ffmpeg,
            args,
            stdin: None,
            timeout: Duration::from_secs(40),
            max_capture: 1024 * 1024,
        },
        &cancel,
        None,
    )?;
    if created.status != 0 {
        bail!("Không tạo được video kiểm thử FFmpeg.");
    }
    let ctx = MediaContext::discover()?;
    let preset = EditPreset {
        width: 360,
        height: 640,
        fit: "pad".into(),
        original_url: "local://test".into(),
        masks: vec![MaskRegion {
            x: 0.1,
            y: 0.7,
            width: 0.8,
            height: 0.12,
            mode: "blur".into(),
        }],
        ..EditPreset::default()
    };
    render_video(&ctx, &source, &output, &preset, None)?;
    let preview = folder.path().join("preview.mp4");
    let short = douyin_media::render::preview_preset(
        &EditPreset {
            width: 720,
            height: 1280,
            fit: "pad".into(),
            trim_start: 0.1,
            ..EditPreset::default()
        },
        1.0,
    )?;
    render_video(&ctx, &source, &preview, &short, None)?;
    let short_info = probe_video(&ctx, &preview)?;
    let duration = short_info["format"]["duration"]
        .as_str()
        .and_then(|value| value.parse::<f64>().ok())
        .or_else(|| short_info["format"]["duration"].as_f64());
    if !duration.is_some_and(|value| (0.3..=1.05).contains(&value)) {
        bail!("FFmpeg edited preview trim failed");
    }
    let correct_video = |info: &serde_json::Value| {
        info["streams"].as_array().is_some_and(|streams| {
            streams
                .iter()
                .any(|s| s["codec_type"] == "video" && s["width"] == 360 && s["height"] == 640)
        })
    };
    if !correct_video(&short_info) {
        bail!("FFmpeg edited preview aspect failed");
    }
    if output.metadata()?.len() < 1024 || !correct_video(&probe_video(&ctx, &output)?) {
        bail!("Render kiểm thử không cho ra video hợp lệ.");
    }
    Ok(())
}

#[cfg(feature = "native-models")]
fn ocr_self_test() -> Result<()> {
    let ctx = MediaContext::discover()?;
    let models = douyin_media::models::discover_ocr_models(None);
    println!(
        "{}",
        douyin_storage::json_dumps(
            &douyin_media::models::offline_ocr_smoke_test(&ctx, &models)?,
            false
        )?
    );
    Ok(())
}
#[cfg(not(feature = "native-models"))]
fn ocr_self_test() -> Result<()> {
    bail!("Development build excludes OCR/ASR. Build the product with --features native-models.")
}

fn ascii_json_pretty(value: &serde_json::Value) -> Result<String> {
    let json = serde_json::to_string_pretty(value)?;
    let mut output = String::new();
    for ch in json.chars() {
        if ch.is_ascii() && ch != '\u{7f}' {
            output.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                output.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    Ok(output)
}

fn doctor() -> Result<()> {
    let ctx = MediaContext::discover()?;
    let engines =
        douyin_media::downloader::DownloadEngines::discover(&user_data_dir().join("tools"));
    let payload = serde_json::json!({ "yt_dlp": douyin_media::downloader::downloader_status(&ctx, &engines), "ocr": douyin_media::models::check_ocr_assets(&douyin_media::models::discover_ocr_models(None)), "ffmpeg": ctx.ffmpeg, "ffprobe": ctx.ffprobe });
    println!("{}", ascii_json_pretty(&payload)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }
    #[test]
    fn original_flag_precedence() {
        assert_eq!(
            parse(&args(&["--doctor", "--self-test", "--version"])),
            Ok(Action::Version)
        );
        assert_eq!(
            parse(&args(&[
                "--ocr-self-test",
                "--render-self-test",
                "--self-test"
            ])),
            Ok(Action::SelfTest)
        );
        assert_eq!(
            parse(&args(&["--doctor", "--ui-smoke-test"])),
            Ok(Action::Ui)
        );
        assert_eq!(parse(&args(&["--ver"])), Ok(Action::Version));
        assert_eq!(parse(&args(&["--unknown", "-h"])), Ok(Action::Help));
    }
    #[test]
    fn argparse_value_repr() {
        assert_eq!(
            ascii_json_pretty(&serde_json::json!({"label":"中😀\u{7f}"})).ok(),
            Some("{\n  \"label\": \"\\u4e2d\\ud83d\\ude00\\u007f\"\n}".into())
        );
        assert_eq!(python_repr("it's"), "\"it's\"");
        assert_eq!(python_repr("a\n\u{200b}"), "'a\\n\\u200b'");
        assert_eq!(python_repr("中😀"), "'中😀'");
    }
    #[test]
    fn original_argument_errors() {
        assert_eq!(
            parse(&args(&["--=x", "--version"])),
            Err(format!(
                "ambiguous option: --=x could match {}",
                FLAGS.join(", ")
            ))
        );
        assert_eq!(
            parse(&args(&["--version=yes"])),
            Err("argument --version: ignored explicit argument 'yes'".into())
        );
        assert_eq!(
            parse(&args(&["--version", "--unknown"])),
            Err("unrecognized arguments: --unknown".into())
        );
        assert_eq!(
            parse(&args(&["--", "--version"])),
            Err("unrecognized arguments: -- --version".into())
        );
    }
}
