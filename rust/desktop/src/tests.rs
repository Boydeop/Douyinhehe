use super::*;
use crate::model::ClipEdit;
use douyin_storage::{assets::AssetRef, projects};
use std::path::Path;

fn app() -> Result<(DesktopApp, tempfile::TempDir)> {
    let root = tempfile::tempdir()?;
    let mut app = DesktopApp::new(true);
    app.initialized = true;
    app.logger = logs::LogWriter::new(root.path().to_owned());
    Ok((app, root))
}
fn pending(app: &mut DesktopApp, name: &str, key: &str) -> Pending {
    let token = app.begin(key);
    Pending {
        name: name.into(),
        key: key.into(),
        token,
        payload: Value::Null,
        forms: app.ui.forms.clone(),
        snapshot: None,
        after_save: None,
    }
}
fn add_clip(app: &mut DesktopApp, path: &Path) {
    app.ui.editor.import(&[path.to_owned()]);
}

#[test]
fn report_completion_order_preserves_newest_table_and_provenance() -> Result<()> {
    for same_path in [false, true] {
        let (mut app, _root) = app()?;
        let ctx = egui::Context::default();
        app.ui
            .forms
            .text
            .insert("report.path".into(), "A.csv".into());
        let old = pending(&mut app, "report", "report");
        app.ui.forms.text.insert(
            "report.path".into(),
            if same_path { "A.csv" } else { "B.csv" }.into(),
        );
        let newest = pending(&mut app, "report", "report");
        app.completed(&newest,json!({"rows":[{"campaign":"B","views":200}],"views":200,"clicks":10,"orders":2,"commission":"4.00"}),&ctx)?;
        app.completed(&old,json!({"rows":[{"campaign":"A","views":100}],"views":100,"clicks":1,"orders":0,"commission":"0.00"}),&ctx)?;
        assert_eq!(app.ui.tables["report"].rows[0]["campaign"], "B");
        assert!(
            app.ui
                .report_source
                .contains(if same_path { "A.csv" } else { "B.csv" })
        );
        assert!(app.ui.results["report"].contains("200"));
    }
    Ok(())
}

#[test]
fn selecting_a_different_report_path_alone_invalidates_old_result() -> Result<()> {
    let (mut app, _root) = app()?;
    let ctx = egui::Context::default();
    let old = pending(&mut app, "report", "report");
    app.action(Action::new("report_path_changed", Value::Null), &ctx)?;
    app.completed(
        &old,
        json!({"rows":[{"campaign":"stale"}],"views":1,"clicks":1,"orders":1,"commission":"1.00"}),
        &ctx,
    )?;
    assert!(app.report_rows.is_empty());
    assert!(app.ui.report_source.contains("Chưa có"));
    Ok(())
}

fn saved_switch_fixture() -> Result<(
    DesktopApp,
    tempfile::TempDir,
    egui::Context,
    Pending,
    PathBuf,
)> {
    let (mut app, root) = app()?;
    let ctx = egui::Context::default();
    let a = root.path().join("A.mp4");
    std::fs::write(&a, b"fixture")?;
    add_clip(&mut app, &a);
    app.ui
        .editor
        .selected_clip_mut()
        .context("clip")?
        .edit
        .brightness = 0.2;
    let project = root.path().join("A.dhproject.json");
    app.ui.editor.project_path = Some(project.clone());
    let snapshot = app.ui.editor.versions.begin_save(app.ui.editor.payload());
    projects::save_project(&project, &snapshot.payload)?;
    let mut save = pending(&mut app, "save_project", "save_project");
    save.payload = json!({"path":project});
    save.snapshot = Some(snapshot);
    let b = root.path().join("B.mp4");
    std::fs::write(&b, b"fixture")?;
    let token = app.begin("load_project");
    save.after_save = Some(Goal::Open {
        document: ProjectDocument {
            clips: vec![(b, json!(ClipEdit::default()))],
            output_folder: String::new(),
        },
        path: root.path().join("B.dhproject.json"),
        token,
    });
    app.ui
        .editor
        .selected_clip_mut()
        .context("clip")?
        .edit
        .brightness = 0.4;
    Ok((app, root, ctx, save, project))
}

#[test]
fn save_completion_rechecks_edits_before_switch_and_cancel_retains_them() -> Result<()> {
    let (mut app, _root, ctx, save, project) = saved_switch_fixture()?;
    app.completed(&save, Value::Null, &ctx)?;
    assert_eq!(
        app.ui
            .editor
            .selected_clip()
            .context("A retained")?
            .edit
            .brightness,
        0.4
    );
    assert!(app.ui.editor.dirty());
    assert_eq!(
        app.ui.editor.versions.saved.payload["clips"][0]["state"]["brightness"],
        0.2
    );
    let modal = app.modal.take().context("must ask about the new edits")?;
    assert!(matches!(modal, Modal::Dirty { .. }));
    app.resolve_modal(3, modal, &ctx);
    assert_eq!(
        app.ui
            .editor
            .selected_clip()
            .context("A retained")?
            .edit
            .brightness,
        0.4
    );
    let disk: Value = serde_json::from_slice(&std::fs::read(project)?)?;
    assert_eq!(disk["clips"][0]["state"]["brightness"], 0.2);
    Ok(())
}

#[test]
fn explicit_discard_is_required_to_switch_after_save_with_new_edits() -> Result<()> {
    let (mut app, _root, ctx, save, _) = saved_switch_fixture()?;
    app.completed(&save, Value::Null, &ctx)?;
    let modal = app.modal.take().context("dirty decision")?;
    app.resolve_modal(2, modal, &ctx);
    assert!(
        app.ui
            .editor
            .project_path
            .as_ref()
            .context("B")?
            .ends_with("B.dhproject.json")
    );
    assert!(!app.ui.editor.dirty());
    Ok(())
}

#[test]
fn newer_edits_while_discard_dialog_open_require_a_new_decision() -> Result<()> {
    let (mut app, _root, ctx, save, _) = saved_switch_fixture()?;
    app.completed(&save, Value::Null, &ctx)?;
    let modal = app.modal.take().context("dirty decision")?;
    app.ui
        .editor
        .selected_clip_mut()
        .context("clip")?
        .edit
        .brightness = 0.45;
    app.resolve_modal(2, modal, &ctx);
    assert!(matches!(app.modal, Some(Modal::Dirty { .. })));
    assert_eq!(
        app.ui.editor.selected_clip().context("A")?.edit.brightness,
        0.45
    );
    Ok(())
}

#[test]
fn obsolete_project_load_does_not_replace_newer_project() -> Result<()> {
    let (mut app, root) = app()?;
    let ctx = egui::Context::default();
    let old = pending(&mut app, "load_project", "load_project");
    let new = pending(&mut app, "load_project", "load_project");
    let document = ProjectDocument {
        clips: Vec::new(),
        output_folder: String::new(),
    };
    app.completed(
        &new,
        json!({"path":root.path().join("B.dhproject.json"),"document":document}),
        &ctx,
    )?;
    app.completed(
        &old,
        json!({"path":root.path().join("A.dhproject.json"),"document":document}),
        &ctx,
    )?;
    assert!(
        app.ui
            .editor
            .project_path
            .as_ref()
            .context("B")?
            .ends_with("B.dhproject.json")
    );
    Ok(())
}

#[test]
fn obsolete_page_result_cannot_replace_current_page() -> Result<()> {
    let (mut app, _) = app()?;
    let ctx = egui::Context::default();
    let old = pending(&mut app, "rows", "rows:sources");
    let new = pending(&mut app, "rows", "rows:sources");
    app.completed(
        &new,
        json!({"table":"sources","rows":[{"id":51}],"next":true}),
        &ctx,
    )?;
    app.completed(
        &old,
        json!({"table":"sources","rows":[{"id":1}],"next":true}),
        &ctx,
    )?;
    assert_eq!(app.ui.tables["sources"].rows[0]["id"], 51);
    Ok(())
}

#[test]
fn generated_asset_attaches_to_its_original_clip_after_selection_changes() -> Result<()> {
    let (mut app, root) = app()?;
    let ctx = egui::Context::default();
    add_clip(&mut app, &root.path().join("first.mp4"));
    add_clip(&mut app, &root.path().join("second.mp4"));
    let target = app.captured_asset_target("voice");
    let id = target["clip_id"].as_u64().context("id")?;
    let mut p = pending(&mut app, "voice", &DesktopApp::asset_key(id, "voice"));
    p.payload = target;
    app.ui.editor.selected = Some(1);
    let voice = root.path().join("voice.wav");
    std::fs::write(&voice, b"audio fixture")?;
    let asset = AssetRef::inspect(&voice, 1)?;
    app.completed(&p, json!({"asset":asset,"kind":"voice"}), &ctx)?;
    assert_eq!(app.ui.editor.clips[0].edit.voice, voice.to_string_lossy());
    assert!(app.ui.editor.clips[1].edit.voice.is_empty());
    Ok(())
}

#[test]
fn manual_asset_edit_invalidates_a_pending_generated_file() -> Result<()> {
    let (mut app, root) = app()?;
    let ctx = egui::Context::default();
    add_clip(&mut app, &root.path().join("clip.mp4"));
    let target = app.captured_asset_target("subtitle");
    let id = target["clip_id"].as_u64().context("id")?;
    let mut p = pending(
        &mut app,
        "translate",
        &DesktopApp::asset_key(id, "subtitle"),
    );
    p.payload = target;
    app.ui
        .editor
        .selected_clip_mut()
        .context("clip")?
        .edit
        .subtitle = "manually chosen.srt".into();
    app.invalidate_asset(id, "subtitle");
    let source = root.path().join("generated.srt");
    std::fs::write(&source, b"1\n00:00:00,000 --> 00:00:01,000\ntext\n")?;
    let asset = AssetRef::inspect(&source, 1)?;
    app.completed(&p, json!({"asset":asset,"kind":"subtitle"}), &ctx)?;
    assert_eq!(
        app.ui.editor.selected_clip().context("clip")?.edit.subtitle,
        "manually chosen.srt"
    );
    Ok(())
}

#[test]
fn channel_form_emits_provider_type_and_integer_zero() -> Result<()> {
    let (mut app, _) = app()?;
    let channel = json!({"id":"target","identifier":"youtube","schema":{"type":"object","required":["count"],"properties":{"count":{"type":["integer","null"]}}}});
    let fields = douyin_integrations::channels::setting_fields(&channel["schema"]);
    app.ui.channels.push(ChannelForm {
        channel,
        selected: true,
        fields,
        values: serde_json::from_value(json!({"count":0}))?,
        enabled: Default::default(),
        error: String::new(),
    });
    let value = app.selected_channels()?;
    assert_eq!(value[0]["provider"], "youtube");
    assert_eq!(value[0]["settings"]["__type"], "youtube");
    assert_eq!(value[0]["settings"]["count"].as_i64(), Some(0));
    Ok(())
}

#[test]
fn native_geometry_summary_separates_storage_and_display() -> Result<()> {
    let (mut app, _) = app()?;
    let ctx = egui::Context::default();
    let p = pending(&mut app, "preflight", "preflight");
    app.completed(&p,json!({"label":"YouTube Shorts","video_codec":"h264","duration_seconds":2,"width":720,"height":1280,"geometry":{"sample_aspect_ratio":"2:1","rotation_ccw_degrees":0,"display_width":1440,"display_height":1280,"display_aspect_ratio":"9:8"},"warnings":["Khung hình khác 9:16"],"cta_hint":"CTA","note":"Kiểm tra file"}),&ctx)?;
    let text = &app.ui.results["preflight"];
    assert!(text.contains("Kích thước lưu trữ: 720 × 1280"));
    assert!(text.contains("Kích thước hiển thị: 1440 × 1280"));
    assert!(text.contains("Tỷ lệ hiển thị: 9:8"));
    assert!(text.contains("Khung hình khác 9:16"));
    assert!(!text.contains("\\n"));
    Ok(())
}

#[test]
fn existing_output_choices_and_twelve_independent_clips_remain_available() -> Result<()> {
    let (mut app, root) = app()?;
    for i in 0..12 {
        add_clip(&mut app, &root.path().join(format!("clip-{i}.mp4")));
    }
    app.ui.editor.clips[0].edit.brightness = 0.2;
    app.ui.editor.clips[11].edit.brightness = 0.4;
    assert_eq!(app.ui.editor.clips.len(), 12);
    assert_eq!(app.ui.editor.clips[0].edit.brightness, 0.2);
    assert_eq!(app.ui.editor.clips[11].edit.brightness, 0.4);
    for expected in [[720, 1280], [1080, 1920], [1280, 720], [720, 720]] {
        assert!(model::FORMATS.iter().any(|(_, size)| *size == expected));
    }
    Ok(())
}

#[test]
fn all_nine_pages_render_in_both_themes() -> Result<()> {
    smoke_test()
}

#[test]
fn a_pending_channel_load_blocks_a_second_cold_load_without_http() -> Result<()> {
    let (mut app, _) = app()?;
    let pending = pending(&mut app, "channels", "channels");
    app.pending.insert("already-running".into(), pending);
    app.action(
        Action::new("channels", json!({"refresh":true})),
        &egui::Context::default(),
    )?;
    assert_eq!(app.pending.len(), 1);
    assert!(app.runtime.records()?.is_empty());
    Ok(())
}

#[test]
fn translation_and_voice_completion_do_not_rewrite_the_users_input_paths() -> Result<()> {
    let (mut app, root) = app()?;
    let ctx = egui::Context::default();
    app.ui
        .forms
        .text
        .insert("translate.src".into(), "source-zh.srt".into());
    app.ui
        .forms
        .text
        .insert("translate.dest".into(), "requested-vi.srt".into());
    app.ui
        .forms
        .text
        .insert("voice.dest".into(), "requested-voice.wav".into());
    let file = root.path().join("generated.srt");
    std::fs::write(&file, b"SRT fixture")?;
    let asset = AssetRef::inspect(&file, 1)?;
    let p = pending(&mut app, "translate", "translate");
    app.completed(&p, json!({"asset":asset,"kind":"subtitle"}), &ctx)?;
    assert_eq!(app.ui.forms.text("translate.src"), "source-zh.srt");
    assert_eq!(app.ui.forms.text("translate.dest"), "requested-vi.srt");
    let p = pending(&mut app, "voice", "voice");
    app.completed(&p, json!({"asset":asset,"kind":"voice"}), &ctx)?;
    assert_eq!(app.ui.forms.text("voice.dest"), "requested-voice.wav");
    Ok(())
}

#[test]
fn transcription_prepares_translation_inputs_without_attaching_to_unrelated_clip() -> Result<()> {
    let (mut app, root) = app()?;
    let ctx = egui::Context::default();
    add_clip(&mut app, &root.path().join("unrelated.mp4"));
    let source = root.path().join("recognized.zh.srt");
    std::fs::write(&source, b"SRT fixture")?;
    let asset = AssetRef::inspect(&source, 1)?;
    let p = pending(&mut app, "transcribe", "asr:video");
    app.completed(&p, json!({"asset":asset,"kind":"subtitle"}), &ctx)?;
    assert!(
        app.ui
            .editor
            .selected_clip()
            .context("clip")?
            .edit
            .subtitle
            .is_empty()
    );
    assert_eq!(app.ui.forms.text("translate.src"), source.to_string_lossy());
    assert_eq!(
        app.ui.forms.text("translate.dest"),
        source.with_extension("vi.srt").to_string_lossy()
    );
    Ok(())
}

#[test]
fn cancelled_asset_verification_preserves_actual_error_categories() -> Result<()> {
    let root = tempfile::tempdir()?;
    let file = root.path().join("asset.mp4");
    std::fs::write(&file, b"original asset")?;
    let asset = AssetRef::inspect(&file, 1)?;
    let cancel = douyin_runtime::CancelToken::new();
    cancel.cancel();
    let error =
        operations::verify_publish_asset(&asset, &cancel).expect_err("cancelled verification");
    assert_eq!(error.kind, douyin_integrations::ErrorKind::Cancelled);
    assert!(!error.definitive());
    std::fs::write(&file, b"changed asset")?;
    let error = operations::verify_publish_asset(&asset, &douyin_runtime::CancelToken::new())
        .expect_err("changed asset");
    assert_eq!(error.kind, douyin_integrations::ErrorKind::Validation);
    std::fs::remove_file(&file)?;
    let error = operations::verify_publish_asset(&asset, &douyin_runtime::CancelToken::new())
        .expect_err("missing asset");
    assert_eq!(error.kind, douyin_integrations::ErrorKind::Io);
    assert!(!error.definitive());
    Ok(())
}

#[test]
fn writable_paths_honor_the_home_override_and_never_use_app_bin() -> Result<()> {
    if std::env::var_os("DOUYIN_DESKTOP_PATH_TEST_CHILD").is_some() {
        let root = PathBuf::from(std::env::var_os("DOUYINHEHE_HOME").context("home override")?);
        assert_eq!(douyin_storage::user_data_dir(), root.join("Douyinhehe"));
        assert_eq!(
            operations::writable_tools_dir(),
            root.join("Douyinhehe/tools")
        );
        assert_ne!(operations::writable_tools_dir(), operations::tools_dir());
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let output = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "tests::writable_paths_honor_the_home_override_and_never_use_app_bin",
            "--nocapture",
        ])
        .env("DOUYIN_DESKTOP_PATH_TEST_CHILD", "1")
        .env("DOUYINHEHE_HOME", root.path())
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn publication_flow_is_single_and_manual_retry_waits_for_completion() -> Result<()> {
    for operation in ["prepare_publish", "publish"] {
        let (mut app, _root) = app()?;
        let p = pending(&mut app, operation, operation);
        app.pending.insert("active-publication".into(), p);
        let ctx = egui::Context::default();
        app.action(Action::new("prepare_publish", Value::Null), &ctx)?;
        assert_eq!(app.pending.len(), 1);
        assert!(
            app.action(Action::new("confirm_not_sent", Value::Null), &ctx)
                .is_err()
        );
        assert!(app.modal.is_none());
    }
    Ok(())
}

#[test]
fn legacy_project_boolean_masks_remain_unchanged_when_saved() -> Result<()> {
    let mut state = serde_json::to_value(ClipEdit::default())?;
    state["masks"] = json!([{"x":false,"y":0.0,"width":true,"height":1.0,"mode":"solid"}]);
    state["brightness"] = json!("0.25");
    state["cta"] = json!(true);
    let mut editor = model::EditorModel::new(String::new());
    editor.apply(
        projects::ProjectDocument {
            clips: vec![("legacy.mp4".into(), state)],
            output_folder: String::new(),
        },
        "legacy.dhproject.json".into(),
    )?;
    let clip = editor.selected_clip().context("clip")?;
    assert_eq!(clip.edit.brightness, 0.25);
    assert_eq!(clip.edit.cta, "True");
    assert_eq!(clip.edit.masks[0].width, 1.0);
    assert_eq!(clip.project_state()["masks"][0]["width"], json!(true));
    assert_eq!(clip.project_state()["masks"][0]["x"], json!(false));
    Ok(())
}
