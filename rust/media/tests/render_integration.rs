use douyin_media::{
    EditPreset, MaskRegion, MediaContext, VideoGeometry,
    render::{self, extract_preview_frame, probe_video, render_video},
};
use std::{fs, path::Path, process::Command};
fn run(args: &[&str]) {
    let output = Command::new("ffmpeg")
        .args(args)
        .output()
        .expect("FFmpeg integration runtime installed");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
fn path(path: &Path) -> &str {
    path.to_str().expect("UTF-8 test directory")
}
fn available() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok()
        && Command::new("ffprobe").arg("-version").output().is_ok()
}
#[test]
fn real_ffmpeg_anamorphic_rotation_preview_and_export_agree() {
    if !available() {
        eprintln!("FFmpeg unavailable; real engine test not run");
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let raw = root.path().join("source.mp4");
    run(&[
        "-v",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "color=white:size=720x1280:rate=5:duration=0.6",
        "-vf",
        "setsar=2",
        "-c:v",
        "libx264",
        "-threads",
        "1",
        path(&raw),
    ]);
    let source = root.path().join("rotated.mp4");
    run(&[
        "-v",
        "error",
        "-y",
        "-display_rotation",
        "90",
        "-i",
        path(&raw),
        "-c",
        "copy",
        path(&source),
    ]);
    let mut ctx = MediaContext::discover().unwrap();
    ctx.threads = 1;
    let geometry = VideoGeometry::from_metadata(&probe_video(&ctx, &source).unwrap()).unwrap();
    assert_eq!(geometry.aspect_label(), "8:9");
    let check = render::delivery_preflight(&ctx, &source, "Nguồn và affiliate", "youtube").unwrap();
    assert_eq!(check["geometry"]["display_aspect_ratio"], "8:9");
    assert!(
        check["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("9:16"))
    );
    let frame = root.path().join("frame.png");
    extract_preview_frame(&ctx, &source, &frame, 0.1, "pad", 360, 640).unwrap();
    let target = root.path().join("output.mp4");
    let preset = EditPreset {
        width: 360,
        height: 640,
        fit: "pad".into(),
        trim_end: Some(0.4),
        ..Default::default()
    };
    render_video(&ctx, &source, &target, &preset, None).unwrap();
    let output = VideoGeometry::from_metadata(&probe_video(&ctx, &target).unwrap()).unwrap();
    assert_eq!(output.aspect_label(), "9:16");
    assert_eq!(output.sar_num, 1);
    assert_eq!(output.sar_den, 1);
    assert_eq!(output.rotation_ccw, 0.0);
    let export_frame = root.path().join("export.png");
    run(&[
        "-v",
        "error",
        "-y",
        "-ss",
        "0.1",
        "-i",
        path(&target),
        "-frames:v",
        "1",
        path(&export_frame),
    ]);
    let (a, b) = (
        image::open(frame).unwrap().to_rgb8(),
        image::open(export_frame).unwrap().to_rgb8(),
    );
    for (x, y) in [(180, 10), (180, 320), (10, 320)] {
        for (ca, cb) in a[(x, y)].0.into_iter().zip(b[(x, y)].0) {
            assert!(
                ca.abs_diff(cb) < 12,
                "preview/export pixel mismatch at {x},{y}: {ca} {cb}"
            )
        }
    }
}
#[test]
fn real_ffmpeg_masks_narration_subtitles_atomic_destination_and_source_protection() {
    if !available() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("nguồn có dấu.mp4");
    run(&[
        "-v",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "color=white:size=360x640:rate=10:duration=1.2",
        "-c:v",
        "libx264",
        "-threads",
        "1",
        path(&source),
    ]);
    let original = fs::read(&source).unwrap();
    let narration = root.path().join("giọng.wav");
    run(&[
        "-v",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=400:duration=0.2",
        path(&narration),
    ]);
    let subtitle = root.path().join("phụ đề's [test].srt");
    fs::write(
        &subtitle,
        "1\n00:00:00,000 --> 00:00:00,800\nNội dung tiếng Việt\n",
    )
    .unwrap();
    let mut ctx = MediaContext::discover().unwrap();
    ctx.threads = 1;
    let preset = EditPreset {
        width: 360,
        height: 640,
        fit: "pad".into(),
        masks: vec![MaskRegion {
            x: 0.05,
            y: 0.05,
            width: 0.25,
            height: 0.15,
            mode: "solid".into(),
        }],
        subtitle: Some(subtitle),
        narration: Some(narration),
        trim_end: Some(1.0),
        ..Default::default()
    };
    let output = root.path().join("kết quả.mp4");
    render_video(&ctx, &source, &output, &preset, None).unwrap();
    let info = probe_video(&ctx, &output).unwrap();
    assert!(
        info["streams"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["codec_type"] == "audio")
    );
    let duration = info["format"]["duration"]
        .as_str()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    assert!((0.9..1.2).contains(&duration));
    let frame = root.path().join("masked.png");
    run(&[
        "-v",
        "error",
        "-y",
        "-i",
        path(&output),
        "-frames:v",
        "1",
        path(&frame),
    ]);
    let image = image::open(frame).unwrap().to_rgb8();
    assert!(image[(40, 50)][0] < 45);
    assert!(image[(200, 250)][0] > 220);
    let bytes = fs::read(&output).unwrap();
    let error = render_video(&ctx, &source, &output, &preset, None).unwrap_err();
    assert_eq!(error.kind, "FileExistsError");
    assert_eq!(fs::read(&output).unwrap(), bytes);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(
        render_video(&ctx, &source, &source, &preset, None)
            .unwrap_err()
            .message
            .contains("Không được ghi đè")
    );
    ctx.cancel.cancel();
    assert_eq!(
        render_video(
            &ctx,
            &source,
            &root.path().join("cancelled.mp4"),
            &preset,
            None
        )
        .unwrap_err()
        .kind,
        "CancelledError"
    );
    assert!(!root.path().join("cancelled.mp4").exists());
}
#[test]
fn cta_keeps_combining_text_and_full_length() {
    let text = "a\u{0301}".repeat(70);
    let layout = douyin_media::overlay::layout_cta(&text, 360, 640, 90, "bottom").unwrap();
    assert_eq!(
        layout
            .lines
            .iter()
            .map(|l| l.text.clone())
            .collect::<String>(),
        text
    );
    assert!(
        layout
            .lines
            .iter()
            .all(|l| l.bounds.0 >= 0 && l.bounds.2 <= 360 && l.bounds.3 <= 640)
    );
}

#[test]
fn fractional_trim_preserves_the_original_ffmpeg_scientific_arguments() {
    // Verified against unchanged media.build_edit_command: both values are 1e-07.
    let preset = EditPreset {
        trim_start: 1e-7,
        trim_end: Some(2e-7),
        ..Default::default()
    };
    let ctx = MediaContext::discover().unwrap();
    let args = render::build_edit_command(
        &ctx,
        Path::new("source.mp4"),
        Path::new("output.mp4"),
        Path::new("overlay.png"),
        &preset,
        None,
    )
    .unwrap();
    for flag in ["-ss", "-t"] {
        let pair = args.windows(2).find(|pair| pair[0] == flag).unwrap();
        assert_eq!(pair[1], "1e-07");
    }
}
