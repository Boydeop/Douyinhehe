//! Native Rust desktop shell. All external work is dispatched through owned
//! worker inputs; UI state applies generation-checked completion messages.
#[cfg(feature = "benchmark-support")]
pub mod benchmark_support;
mod logs;
mod model;
mod native_smoke;
mod operations;
mod pages;
mod playback;
mod search;
mod smoke_seed;
mod theme;

use anyhow::{Context, Result};
use base64::Engine;
use douyin_runtime::{JobEvent, LatestRequest, Resource, Runtime, RuntimeError};
use douyin_storage::projects::{ProjectDocument, ProjectSnapshot};
use eframe::egui::{self, ColorImage, TextureOptions};
use model::{Action, ChannelForm, PAGES, UiState};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone)]
enum Goal {
    Open {
        document: ProjectDocument,
        path: PathBuf,
        token: u64,
    },
    Close,
}
enum Modal {
    Dirty { goal: Goal, decision: Value },
    CancelJobs { snapshot: Value },
    Publish(Value),
    Confirm { message: String, action: Action },
}
struct Pending {
    name: String,
    key: String,
    token: u64,
    payload: Value,
    forms: model::Forms,
    snapshot: Option<ProjectSnapshot>,
    after_save: Option<Goal>,
}
pub struct DesktopApp {
    ui: UiState,
    runtime: Runtime,
    pending: HashMap<String, Pending>,
    latest: HashMap<String, LatestRequest>,
    playback: playback::Playback,
    playback_generation: u64,
    last_frame: u64,
    last_player_error: Option<String>,
    modal: Option<Modal>,
    closing: bool,
    close_ready: bool,
    close_snapshot: Option<Value>,
    after_dialog_save: Option<Goal>,
    save_active: bool,
    queue_active: bool,
    queue_totals: (u64, u64),
    cta_due: Option<Instant>,
    asset_versions: HashMap<String, u64>,
    report_rows: Vec<Value>,
    previous_filters: (String, String, String),
    paste_download: bool,
    initialized: bool,
    logger: logs::LogWriter,
    close_preferences: bool,
    native_smoke: Option<native_smoke::NativeSmoke>,
    #[cfg(feature = "benchmark-support")]
    benchmark_workload: Option<benchmark_support::Workload>,
}

impl DesktopApp {
    pub fn new(test_audio: bool) -> Self {
        // Discovery is performed by the dedicated playback thread for sources;
        // executable names also resolve through PATH or packaged FFMPEG overrides.
        let executable = std::env::current_exe().ok();
        let bin = executable
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| p.join("bin"));
        let binary = |name: &str| {
            let filename = if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.into()
            };
            let bundled = bin.as_ref().map(|p| p.join(&filename));
            std::env::var_os(name.to_uppercase())
                .map(PathBuf::from)
                .or(bundled)
                .unwrap_or_else(|| PathBuf::from(filename))
        };
        let playback = playback::Playback::new(binary("ffmpeg"), binary("ffprobe"), test_audio);
        Self {
            ui: UiState::new(),
            runtime: Runtime::new(),
            pending: HashMap::new(),
            latest: HashMap::new(),
            playback,
            playback_generation: 0,
            last_frame: 0,
            last_player_error: None,
            modal: None,
            closing: false,
            close_ready: false,
            close_snapshot: None,
            after_dialog_save: None,
            save_active: false,
            queue_active: false,
            queue_totals: (0, 0),
            cta_due: None,
            asset_versions: HashMap::new(),
            report_rows: Vec::new(),
            previous_filters: (String::new(), String::new(), String::new()),
            paste_download: false,
            initialized: false,
            logger: logs::LogWriter::new(douyin_storage::user_data_dir()),
            close_preferences: false,
            native_smoke: None,
            #[cfg(feature = "benchmark-support")]
            benchmark_workload: None,
        }
    }
    fn log(&mut self, text: impl AsRef<str>) {
        let text = douyin_runtime::logging::redact(text.as_ref(), &[]);
        self.logger.write(text.clone());
        self.ui.log_lines.push(text);
        let extra = self.ui.log_lines.len().saturating_sub(1000);
        self.ui.log_lines.drain(..extra);
    }
    fn alert(&mut self, text: impl AsRef<str>) {
        let text = douyin_runtime::logging::redact(text.as_ref(), &[]);
        self.log(&text);
        self.ui.alert = Some(text);
    }
    fn begin(&mut self, key: &str) -> u64 {
        let token = self.latest.entry(key.into()).or_default().begin();
        let old: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, p)| p.key == key)
            .map(|(id, _)| id.clone())
            .collect();
        for id in old {
            self.runtime.cancel(&id);
        }
        token
    }
    fn current(&self, key: &str, token: u64) -> bool {
        self.latest.get(key).is_some_and(|gate| gate.current(token))
    }
    fn submit(&mut self, name: &str, payload: Value, key: Option<String>) -> Option<String> {
        let key = key.unwrap_or_else(|| name.into());
        let token = self.begin(&key);
        let forms = self.ui.forms.clone();
        let task_forms = forms.clone();
        let task_payload = payload.clone();
        let operation = name.to_owned();
        let resource = if matches!(
            name,
            "export" | "render_preview" | "run_queue" | "mask_frame" | "ocr"
        ) {
            Resource::Render
        } else if name == "transcribe" {
            Resource::Asr
        } else {
            Resource::General
        };
        let logger = self.logger.clone();
        #[cfg(feature = "benchmark-support")]
        let benchmark_workload = self.benchmark_workload.clone();
        let result = self.runtime.submit(name, resource, move |task| {
            if operation == "export_logs" {
                logger
                    .flush()
                    .map_err(|e| RuntimeError::Failed(e.to_string()))?;
            }
            #[cfg(feature = "benchmark-support")]
            let result = match benchmark_workload.as_ref().and_then(|workload| {
                workload.execute(&operation, &task_forms, &task_payload, &task)
            }) {
                Some(result) => result,
                None => operations::execute(&operation, &task_forms, &task_payload, &task),
            };
            #[cfg(not(feature = "benchmark-support"))]
            let result = operations::execute(&operation, &task_forms, &task_payload, &task);
            match result {
                Ok(value) if value["cancelled"] == true => Err(RuntimeError::Cancelled {
                    partial: Some(value),
                }),
                Ok(value) => {
                    task.check()?;
                    Ok(value)
                }
                Err(_error) if task.cancel.is_cancelled() => {
                    Err(RuntimeError::Cancelled { partial: None })
                }
                Err(error) => Err(RuntimeError::Failed(format!("{error:#}"))),
            }
        });
        match result {
            Ok(id) => {
                self.pending.insert(
                    id.clone(),
                    Pending {
                        name: name.into(),
                        key,
                        token,
                        payload,
                        forms,
                        snapshot: None,
                        after_save: None,
                    },
                );
                Some(id)
            }
            Err(error) => {
                self.alert(error.to_string());
                None
            }
        }
    }
    fn rows(&mut self, key: &str, page: usize, counts: bool) {
        let table = self.ui.tables.entry(key.into()).or_default();
        table.page = page;
        table.loading = true;
        table.status = "Đang tải…".into();
        table.selected = None;
        self.submit(
            "rows",
            json!({"table":key,"page":page,"counts":counts}),
            Some(format!("rows:{key}")),
        );
    }
    fn load_page(&mut self, page: usize) {
        match page {
            0 => self.rows("sources", 0, true),
            1 => self.rows("downloads", 0, true),
            4 => self.rows("products", 0, true),
            5 => self.rows("receipts", 0, true),
            7 => self.rows("queue", 0, true),
            _ => {}
        }
    }
    fn open_current(&mut self) {
        if let Some(clip) = self.ui.editor.selected_clip() {
            let path = clip.path.clone();
            self.ui.editor.current_playback = Some(path.clone());
            self.ui.editor.masks_visible = false;
            self.ui.video_texture = None;
            self.ui.mask_texture = None;
            self.playback_generation = self.playback.open(path);
            self.last_player_error = None;
            self.last_frame = 0;
            self.cta_due = Some(Instant::now());
        } else {
            self.playback.close();
            self.ui.video_texture = None;
        }
    }
    fn asset_key(id: u64, kind: &str) -> String {
        format!("asset:{id}:{kind}")
    }
    fn invalidate_asset(&mut self, id: u64, kind: &str) {
        let key = Self::asset_key(id, kind);
        *self.asset_versions.entry(key.clone()).or_default() += 1;
        self.begin(&key);
    }
    fn captured_asset_target(&mut self, kind: &str) -> Value {
        if let Some(clip) = self.ui.editor.selected_clip() {
            let id = clip.id;
            let key = Self::asset_key(id, kind);
            let version = self.asset_versions.entry(key).or_default();
            *version += 1;
            json!({"clip_id":id,"version":*version,"kind":kind})
        } else {
            json!({"version":1,"kind":kind})
        }
    }

    fn action(&mut self, action: Action, ctx: &egui::Context) -> Result<()> {
        let payload = action.payload;
        match action.name.as_str(){
            "navigate"=>{self.ui.page=payload.as_u64().context("Missing page")?as usize;self.load_page(self.ui.page);}
            "browse"=>{self.submit("dialog",payload.clone(),Some(format!("dialog:{}",payload["key"])));}
            "table_refresh"|"table_page"=>{let key=payload["table"].as_str().context("Missing table")?;let page=payload["page"].as_u64().map(|n|n as usize).unwrap_or_else(||self.ui.tables.get(key).map_or(0,|t|t.page));if key=="report"{self.report_page(page);}else{self.rows(key,page,action.name=="table_refresh");}}
            "score"=>{let score=[("visual",0.30),("engagement",0.25),("product",0.20),("legibility",0.15),("freshness",0.10)].into_iter().map(|(k,w)|self.ui.forms.number(&format!("research.{k}"))*w).sum::<f64>();self.ui.results.insert("score".into(),format!("{:.1}/100 · heuristic, không dự đoán doanh thu",douyin_domain::numbers::round_float(score,1)?));}
            "paste_download"=>{self.paste_download=true;ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);}
            "import_dialog"=>{self.submit("dialog",json!({"key":"import","kind":"files","title":"Nhập video"}),Some("dialog:import".into()));}
            "import_files"=>{self.submit("import",payload,None);}
            "import_download"=>{let table=self.ui.tables.get("downloads").context("Chưa tải lịch sử")?;let row=table.selected.and_then(|i|table.rows.get(i)).context("Chọn một video đã tải")?;let path=row["downloaded_file"].as_str().filter(|s|!s.is_empty()).context("Nguồn chưa có tệp tải")?;self.submit("import",json!({"files":[path]}),None);self.ui.page=2;}
            "select_clip"=>{self.ui.editor.selected=Some(payload.as_u64().context("Missing clip")?as usize);if let Some(clip)=self.ui.editor.selected_clip_mut(){clip.raw_mask_mode=None;}self.open_current();}
            "remove_clip"=>{if let Some(index)=self.ui.editor.selected{let id=self.ui.editor.clips[index].id;self.ui.editor.clips.remove(index);self.invalidate_asset(id,"voice");self.invalidate_asset(id,"subtitle");self.ui.editor.selected=(!self.ui.editor.clips.is_empty()).then_some(index.min(self.ui.editor.clips.len().saturating_sub(1)));self.open_current();}}
            "clear_clips"=>{self.ui.editor.clips.clear();self.ui.editor.selected=None;self.open_current();}
            "play_pause"=>self.playback.play(!self.ui.playback_playing),"seek"=>self.playback.seek(payload.as_f64().context("Missing seek")?),"volume"=>self.playback.volume(payload.as_f64().context("Missing volume")?as f32),
            "mark_in"|"mark_out"=>{let seconds=self.ui.playback_position;if let Some(clip)=self.ui.editor.selected_clip_mut(){if action.name=="mark_in"{clip.edit.trim_start=seconds;}else{clip.edit.trim_end=seconds;}clip.revision+=1;}}
            "original"=>self.open_current(),"return_playback"=>self.ui.editor.masks_visible=false,
            "invalidate_frame"=>{self.cta_due=Some(Instant::now());if let Some(clip)=self.ui.editor.selected_clip_mut(){clip.raw_mask_values=None;}self.begin("mask_frame");self.ui.mask_texture=None;self.ui.editor.mask_frame=None;self.ui.editor.masks_visible=false;self.ui.editor.status="Đã đổi khung / căn ảnh; vùng che cũ đã xóa. Nạp lại khung trước khi khoanh vùng.".into();}
            "mask_frame"=>{self.playback.play(false);let clip=self.ui.editor.selected_clip().context("Chọn video trước")?.clone();self.ui.editor.status="Đang tải khung hình để khoanh vùng…".into();self.submit("mask_frame",json!({"clip":clip,"seconds":self.ui.playback_position}),None);}
            "add_mask"=>{let numbers=payload.as_array().context("Invalid mask")?;let(x,y,w,h)=(numbers[0].as_f64().unwrap_or(0.0),numbers[1].as_f64().unwrap_or(0.0),numbers[2].as_f64().unwrap_or(0.0),numbers[3].as_f64().unwrap_or(0.0));if w>0.01&&h>0.005&&let Some(clip)=self.ui.editor.selected_clip_mut()&&clip.edit.masks.len()<12{clip.edit.masks.push(douyin_media::MaskRegion{x,y,width:w,height:h,mode:clip.edit.mask_mode.clone()});clip.revision+=1;}}
            "ocr"=>{let clip=self.ui.editor.selected_clip().context("Chọn video trước")?.clone();let frame=self.ui.editor.mask_frame.as_ref().context("Nạp khung vùng che trước khi OCR.")?;if frame.clip_id!=clip.id||frame.geometry!=(clip.edit.output_size,clip.edit.fit_mode.clone()){anyhow::bail!("Khung vùng che không còn khớp cấu hình clip.");}let frame_token=frame.token;self.submit("ocr",json!({"clip_id":clip.id,"revision":clip.revision,"frame_token":frame_token,"path":self.ui.mask_path}),None);}
            "cta_changed"=>self.cta_due=Some(Instant::now()+Duration::from_millis(300)),
            "invalidate_asset"=>self.invalidate_asset(payload["id"].as_u64().context("Missing clip id")?,payload["kind"].as_str().context("Missing kind")?),
            "save_project_dialog"=>self.save_project(None),
            "open_project_dialog"=>{if self.save_active{anyhow::bail!("Đang lưu project; chờ hoàn tất trước khi mở project khác.");}self.submit("dialog",json!({"key":"open_project","kind":"file","title":"Mở project"}),Some("dialog:open_project".into()));}
            "render_preview"|"export_one"|"export_all"=>{if !self.ui.editor.rights{anyhow::bail!("Hãy xác nhận quyền chỉnh sửa và sử dụng các video ở tab Xuất.");}let clips=if action.name=="export_all"{self.ui.editor.clips.clone()}else{vec![self.ui.editor.selected_clip().context("Chọn video trước")?.clone()]};if clips.is_empty(){anyhow::bail!("Chưa có clip để xuất.");}let operation=if action.name=="render_preview"{"render_preview"}else{"export"};if self.pending.values().any(|p|p.name==operation||p.name=="prepare_export"){anyhow::bail!("Tác vụ xuất này đang chạy.");}let output=if operation=="render_preview"{douyin_storage::user_data_dir().join("previews").to_string_lossy().into_owned()}else{self.ui.editor.output.clone()};self.submit("prepare_export",json!({"clips":clips,"output":output,"rights":true,"operation":operation,"batch":action.name=="export_all"}),None);}
            "submit_prepared_export"=>{let operation=payload["operation"].as_str().context("Missing prepared operation")?.to_owned();self.submit(&operation,payload,None);}

            "open_export"=>{let path=self.ui.editor.preview_path.clone().context("Chưa xuất video")?;self.submit("open_path",json!({"path":path}),None);}
            "open_download_folder"=>{self.submit("open_path",json!({"path":self.ui.forms.text("download.folder")}),None);}
            "cancel_download"|"cancel_queue"|"cancel_asr"=>{if action.name=="cancel_queue"{self.queue_active=false;}let names=match action.name.as_str(){"cancel_download"=>vec!["download"],"cancel_asr"=>vec!["transcribe"],_=>vec!["run_queue"]};for(id,p)in &self.pending{if names.contains(&p.name.as_str()){self.runtime.cancel(id);}}}
            "report_path_changed"=>{self.begin("report");self.ui.report_status="Đã chọn CSV; chưa tổng hợp. Báo cáo đang xem được giữ.".into();}
            "report"=>{self.ui.report_status=format!("Đang xử lý: {}…",self.ui.forms.text("report.path"));self.submit("report",Value::Null,None);}
            "transcribe"=>{self.submit("transcribe",json!({"version":1}),Some(format!("asr:{}",self.ui.forms.text("subtitle.file"))));}
            "translate"|"voice"=>{let kind=if action.name=="voice"{"voice"}else{"subtitle"};let target=self.captured_asset_target(kind);let key=target["clip_id"].as_u64().map(|id|Self::asset_key(id,kind));self.submit(&action.name,target,key);}
            "channels"=>{if !self.pending.values().any(|pending|pending.name=="channels"){self.submit("channels",payload,None);}}
            "prepare_publish"=>{if self.publication_busy(){return Ok(());}let targets=if self.ui.forms.flag("publish.advanced"){serde_json::from_str(self.ui.forms.text("publish.targets"))?}else{self.selected_channels()?};self.submit("prepare_publish",json!({"targets":targets}),None);}
            "reconcile"|"confirm_not_sent"=>{if action.name=="confirm_not_sent"&&self.publication_busy(){anyhow::bail!("Lượt gửi đang hoạt động. Chờ kết quả trước khi đối soát.");}let table=self.ui.tables.get("receipts").context("Chưa có receipt")?;let row=table.selected.and_then(|i|table.rows.get(i)).context("Chọn receipt cần đối soát")?.clone();if action.name=="confirm_not_sent"{self.modal=Some(Modal::Confirm{message:"Chỉ xác nhận sau khi đã kiểm tra Postiz và chắc chắn chưa tạo bài. Đây là bước cho phép gửi một yêu cầu mới.".into(),action:Action::new("mark_not_sent",row)});}else{self.submit("reconcile",row,None);}}
            "download_update"=>self.modal=Some(Modal::Confirm{message:"Tải và cập nhật yt-dlp.exe từ GitHub chính thức, kiểm tra chữ ký SHA-256 trước khi cài?".into(),action:Action::new("download_update_confirmed",json!({"confirmed":true}))}),
            "download_update_confirmed"=>{self.submit("download_update",payload,None);},
            "confirm_scrub"=>self.modal=Some(Modal::Confirm{message:"Xóa metadata riêng tư trong thư viện? Video và project được giữ nguyên.".into(),action:Action::new("privacy_scrub",Value::Null)}),
            "start_queue"=>{if self.queue_active{anyhow::bail!("Batch đang chạy.");}self.queue_active=true;self.queue_totals=(0,0);self.submit("run_queue",Value::Null,None);}
            "retry_selected"=>{let table=self.ui.tables.get("queue").context("Chưa tải hàng đợi")?;let row=table.selected.and_then(|i|table.rows.get(i)).context("Chọn job lỗi")?;self.submit("retry_selected",json!({"id":row["id"]}),None);}
            "export_logs"=>{self.submit("export_logs",json!({"text":self.ui.log_lines.join("\n")}),None);}
            _=>{self.submit(&action.name,payload,None);}
        }
        Ok(())
    }

    fn publication_busy(&self) -> bool {
        self.pending
            .values()
            .any(|p| matches!(p.name.as_str(), "prepare_publish" | "publish"))
            || matches!(self.modal, Some(Modal::Publish(_)))
    }
    fn selected_channels(&self) -> Result<Value> {
        let channels: Vec<_> = self
            .ui
            .channels
            .iter()
            .map(|form| form.channel.clone())
            .collect();
        let selections: Vec<_> = self
            .ui
            .channels
            .iter()
            .map(|form| douyin_integrations::channels::ChannelSelection {
                selected: form.selected,
                enabled: form.enabled.clone(),
                values: form.values.clone(),
            })
            .collect();
        Ok(json!(douyin_integrations::channels::selected_channels(
            &channels,
            &selections
        )?))
    }

    fn report_page(&mut self, page: usize) {
        let t = self.ui.tables.entry("report".into()).or_default();
        t.page = page;
        t.rows = self
            .report_rows
            .iter()
            .skip(page * 50)
            .take(50)
            .cloned()
            .collect();
        t.has_next = self.report_rows.len() > (page + 1) * 50;
        t.loading = false;
    }

    fn save_project(&mut self, after: Option<Goal>) {
        if self.save_active {
            self.alert("Đang lưu project; chỉnh sửa hiện tại vẫn được giữ.");
            return;
        }
        if let Some(path) = self.ui.editor.project_path.clone() {
            self.start_save(path, after);
        } else {
            self.after_dialog_save = after;
            self.submit(
                "dialog",
                json!({"key":"save_project","kind":"save","title":"Lưu project .dhproject.json"}),
                Some("dialog:save_project".into()),
            );
        }
    }
    fn start_save(&mut self, path: PathBuf, after: Option<Goal>) {
        let captured = self.ui.editor.payload();
        let snapshot = self.ui.editor.versions.begin_save(captured);
        let payload = json!({"path":path,"snapshot":snapshot.payload});
        if let Some(id) = self.submit("save_project", payload, None) {
            if let Some(pending) = self.pending.get_mut(&id) {
                pending.snapshot = Some(snapshot);
                pending.after_save = after;
            }
            self.save_active = true;
            self.ui.editor.status =
                format!("Đang lưu {}… Có thể tiếp tục chỉnh sửa.", path.display());
        }
    }
    fn request_goal(&mut self, goal: Goal) {
        if self.ui.editor.dirty() {
            let decision = self.ui.editor.payload();
            self.modal = Some(Modal::Dirty { goal, decision });
        } else {
            self.apply_goal(goal);
        }
    }
    fn apply_goal(&mut self, goal: Goal) {
        match goal {
            Goal::Open {
                document,
                path,
                token,
            } => {
                if self.current("load_project", token) {
                    match self.ui.editor.apply(document, path.clone()) {
                        Ok(()) => {
                            self.ui.editor.status = format!("Đang xem project {}", path.display());
                            self.open_current();
                        }
                        Err(error) => self.alert(error.to_string()),
                    }
                }
            }
            Goal::Close => {
                let snapshot = self.ui.editor.payload();
                if self.runtime.active() {
                    self.modal = Some(Modal::CancelJobs { snapshot });
                } else {
                    self.close_snapshot = Some(snapshot);
                    self.closing = true;
                    self.close_preferences = false;
                }
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        for event in self.runtime.drain_events() {
            match event {
                JobEvent::Progress { id: _, message } => self.log(message),
                JobEvent::Submitted(record) => self.log(format!("▶ {}", record.title)),
                JobEvent::Started { .. } => {}
                JobEvent::Completed { record, result } => {
                    let Some(pending) = self.pending.remove(&record.id) else {
                        continue;
                    };
                    if !self.current(&pending.key, pending.token) {
                        continue;
                    }
                    if pending.name == "save_project" {
                        self.save_active = false;
                    }
                    match result {
                        Ok(value) => {
                            self.log(format!("✓ {}", pending.name));
                            if let Err(error) = self.completed(&pending, value, ctx) {
                                self.runtime
                                    .callback_failed(&record.id, &format!("{error:#}"));
                                self.alert(format!("{}: {error:#}", pending.name));
                            }
                        }
                        Err(error) => {
                            if matches!(pending.name.as_str(), "smoke_seed" | "save_screenshot")
                                && let Some(smoke) = self.native_smoke.as_mut()
                            {
                                smoke.failed = Some(error.clone());
                            }
                            if let Some(value) = record.partial_result
                                && let Err(cause) = self.completed(&pending, value, ctx)
                            {
                                self.alert(cause.to_string());
                            }
                            if pending.name == "save_project" {
                                if let Some(snapshot) = pending.snapshot.as_ref() {
                                    self.ui.editor.versions.abort_save(snapshot);
                                }
                                self.ui.editor.status =
                                    "Chưa lưu được project; chỉnh sửa vẫn được giữ.".into();
                                self.closing = false;
                            }
                            if pending.name == "preferences" && self.closing {
                                self.closing = false;
                                self.close_preferences = false;
                            }
                            if pending.name == "report" {
                                self.ui.report_status =
                                    "Không tải được CSV mới; báo cáo đang xem được giữ.".into();
                            }
                            if pending.name == "rows"
                                && let Some(table) = pending.payload["table"].as_str()
                                && let Some(t) = self.ui.tables.get_mut(table)
                            {
                                t.loading = false;
                                t.status = error.clone();
                            }
                            if pending.name == "run_queue" {
                                self.queue_active = false;
                                self.rows("queue", 0, true);
                            }
                            if record.state != douyin_runtime::JobState::Cancelled {
                                self.alert(error);
                            } else {
                                self.log(format!("Đã hủy {}", pending.name));
                            }
                        }
                    }
                }
            }
        }
        self.ui.task_records = self.runtime.records().unwrap_or_default();
        if self.closing && !self.runtime.active() {
            if self.close_snapshot.as_ref() == Some(&self.ui.editor.payload()) {
                if self.close_preferences {
                    self.close_ready = true;
                } else {
                    self.close_preferences = true;
                    self.submit("preferences", Value::Null, None);
                }
            } else {
                self.closing = false;
                self.close_preferences = false;
                self.request_goal(Goal::Close);
            }
        }
        let state = self.playback.snapshot();
        if state.generation == self.playback_generation {
            self.ui.playback_position = state.position;
            self.ui.playback_duration = state.info.as_ref().map_or(0.0, |m| m.duration);
            self.ui.playback_playing = state.playing;
            if state.frame_version != self.last_frame
                && let Some(frame) = state.frame
            {
                let image = ColorImage::from_rgb(
                    [
                        douyinhehe_desktop_spike::player::WIDTH,
                        douyinhehe_desktop_spike::player::HEIGHT,
                    ],
                    &frame.rgb,
                );
                if let Some(texture) = self.ui.video_texture.as_mut() {
                    texture.set(image, TextureOptions::LINEAR);
                } else {
                    self.ui.video_texture =
                        Some(ctx.load_texture("video-playback", image, TextureOptions::LINEAR));
                }
                self.last_frame = state.frame_version;
            }
            if state.error != self.last_player_error {
                self.last_player_error = state.error.clone();
                if let Some(error) = state.error {
                    self.alert(error);
                }
            }
        }
        if self.cta_due.is_some_and(|due| Instant::now() >= due) {
            self.cta_due = None;
            if let Some(clip) = self.ui.editor.selected_clip() {
                let preset = clip.edit.preset();
                self.ui.cta_feedback = format!("{}/140 ký tự", preset.cta.chars().count());
                self.submit("cta_preview", json!(preset), None);
            }
        }
    }

    fn completed(&mut self, p: &Pending, value: Value, ctx: &egui::Context) -> Result<()> {
        if !self.current(&p.key, p.token) {
            return Ok(());
        }
        match p.name.as_str() {
            "smoke_seed" => {
                self.apply_smoke_seed(p, &value, ctx)?;
            }
            "save_screenshot" => {
                if let Some(smoke) = self.native_smoke.as_mut() {
                    smoke.captured();
                }
            }
            "initialize" => {
                let prefs: douyin_storage::settings::Preferences =
                    serde_json::from_value(value["preferences"].clone())?;
                if let Some(appearance) = prefs.appearance {
                    self.ui
                        .forms
                        .flags
                        .insert("appearance.light".into(), appearance == "light");
                }
                if let Some(threads) = prefs.cpu_threads {
                    self.ui
                        .forms
                        .numbers
                        .insert("cpu.threads".into(), threads as f64);
                }
                if let Some(url) = prefs.legacy.get("postiz_url") {
                    self.ui.forms.text.insert("postiz.url".into(), url.clone());
                }
                if let Some(raw) = prefs.legacy.get("native_window_geometry")
                    && let Ok(geometry) = serde_json::from_str::<Value>(raw)
                {
                    if let (Some(w), Some(h)) =
                        (geometry["width"].as_f64(), geometry["height"].as_f64())
                        && w >= 900.0
                        && h >= 600.0
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                            w as f32, h as f32,
                        )));
                    }
                    if let (Some(x), Some(y)) = (geometry["x"].as_f64(), geometry["y"].as_f64())
                        && x.is_finite()
                        && y.is_finite()
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                            x as f32, y as f32,
                        )));
                    }
                }
                if let Some(font) = value["font"].as_str() {
                    let bytes = base64::engine::general_purpose::STANDARD.decode(font)?;
                    let mut fonts = egui::FontDefinitions::default();
                    fonts
                        .font_data
                        .insert("cjk".into(), egui::FontData::from_owned(bytes).into());
                    fonts
                        .families
                        .entry(egui::FontFamily::Proportional)
                        .or_default()
                        .push("cjk".into());
                    ctx.set_fonts(fonts);
                }
                self.load_page(self.ui.page);
                self.submit("glossary_load", Value::Null, None);
            }
            "dialog" => self.dialog_completed(p, &value, ctx)?,
            "import" => {
                let files: Vec<PathBuf> = serde_json::from_value(value["files"].clone())?;
                self.ui.editor.import(&files);
                self.ui.page = 2;
                self.open_current();
            }
            "rows" => {
                let key = value["table"]
                    .as_str()
                    .context("Table response has no table")?;
                let table = self.ui.tables.entry(key.into()).or_default();
                table.rows = serde_json::from_value(value["rows"].clone())?;
                table.has_next = value["next"] == true;
                table.loading = false;
                table.status = format!("{} dòng", table.rows.len());
                if !value["counts"].is_null() {
                    self.ui.queue_summary = format!(
                        "Hàng đợi · chờ {} · đang chạy {} · xong {} · lỗi {}",
                        value["counts"]["pending"],
                        value["counts"]["running"],
                        value["counts"]["done"],
                        value["counts"]["failed"]
                    );
                }
            }
            "save_source" => {
                self.ui.results.insert(
                    "score".into(),
                    format!("Đã lưu nguồn #{} · điểm {}", value["id"], value["score"]),
                );
                self.rows("sources", 0, true);
            }
            "save_product" => self.rows("products", 0, true),
            "download" => {
                self.ui.results.insert(
                    "download".into(),
                    format!(
                        "{} video đã xác minh{}",
                        value["files"].as_array().map_or(0, Vec::len),
                        if value["cancelled"] == true {
                            " · đã hủy phần còn lại"
                        } else {
                            ""
                        }
                    ),
                );
                self.rows("downloads", 0, true);
            }
            "save_project" => {
                if let Some(snapshot) = p.snapshot.as_ref() {
                    self.ui.editor.versions.finish_save(snapshot);
                }
                self.ui.editor.project_path = Some(PathBuf::from(
                    p.payload["path"].as_str().context("Missing saved path")?,
                ));
                let dirty = self.ui.editor.dirty();
                self.ui.editor.status = if dirty {
                    "Đã lưu snapshot · còn chỉnh sửa mới chưa lưu."
                } else {
                    "Đã lưu project."
                }
                .into();
                if let Some(goal) = p.after_save.clone() {
                    self.request_goal(goal);
                }
            }
            "load_project" => {
                let document: ProjectDocument = serde_json::from_value(value["document"].clone())?;
                let path: PathBuf = serde_json::from_value(value["path"].clone())?;
                self.ui.editor.status =
                    format!("Đang chuyển sang {} · chờ lưu/xác nhận", path.display());
                self.request_goal(Goal::Open {
                    document,
                    path,
                    token: p.token,
                });
            }
            "mask_frame" => {
                let id = value["clip_id"].as_u64().context("Missing clip")?;
                let revision = value["revision"].as_u64().context("Missing revision")?;
                if self
                    .ui
                    .editor
                    .selected_clip()
                    .is_some_and(|c| c.id == id && c.revision == revision)
                {
                    let (size, rgba) = decode_image(&value)?;
                    self.ui.mask_texture = Some(ctx.load_texture(
                        "mask-frame",
                        ColorImage::from_rgba_unmultiplied(size, &rgba),
                        TextureOptions::LINEAR,
                    ));
                    self.ui.mask_path = value["path"].as_str().unwrap_or("").into();
                    self.ui.editor.mask_frame = Some(model::egui_image::Image {
                        token: p.token,
                        clip_id: id,
                        geometry: self
                            .ui
                            .editor
                            .selected_clip()
                            .map(|c| (c.edit.output_size, c.edit.fit_mode.clone()))
                            .context("Missing selected clip")?,
                    });
                    self.ui.editor.masks_visible = true;
                    self.ui.editor.status =
                        "Kéo chuột trái để khoanh vùng; chuột phải hoàn tác.".into();
                }
            }
            "ocr" => {
                let id = p.payload["clip_id"].as_u64();
                let revision = p.payload["revision"].as_u64();
                if self.ui.editor.mask_frame.as_ref().map(|f| f.token)
                    == p.payload["frame_token"].as_u64()
                    && let Some(clip) = self.ui.editor.selected_clip_mut()
                    && Some(clip.id) == id
                    && Some(clip.revision) == revision
                {
                    let regions: Vec<douyin_media::MaskRegion> =
                        serde_json::from_value(value["regions"].clone())?;
                    clip.edit.masks = regions;
                    clip.raw_mask_values = None;
                    clip.revision += 1;
                }
            }
            "cta_preview" => {
                let (size, rgba) = decode_image(&value)?;
                self.ui.cta_texture = Some(ctx.load_texture(
                    "cta-preview",
                    ColorImage::from_rgba_unmultiplied(size, &rgba),
                    TextureOptions::LINEAR,
                ));
                self.ui.cta_feedback = format!(
                    "{}/140 ký tự · {} dòng · font {}{}",
                    p.payload["cta"].as_str().unwrap_or("").chars().count(),
                    value["lines"],
                    value["font_size"],
                    if value["reduced"] == true {
                        " (đã giảm để vừa khung)"
                    } else {
                        ""
                    }
                );
            }
            "prepare_export" => {
                let warnings = value["warnings"].as_u64().unwrap_or(0);
                let count = value["clips"].as_array().map_or(0, Vec::len);
                if warnings > 0 || value["batch"] == true {
                    let message = format!(
                        "Xuất {count} clip với thiết lập riêng từng clip?\nCó {warnings} cảnh báo phụ đề về tốc độ đọc/độ dài.\nFile gốc sẽ không bị ghi đè."
                    );
                    self.modal = Some(Modal::Confirm {
                        message,
                        action: Action::new("submit_prepared_export", value),
                    });
                } else {
                    let operation = value["operation"]
                        .as_str()
                        .context("Missing export operation")?
                        .to_owned();
                    self.submit(&operation, value, None);
                }
            }
            "export" | "render_preview" => {
                let files: Vec<PathBuf> = serde_json::from_value(value["files"].clone())?;
                if let Some(failures) = value["failures"].as_array().filter(|v| !v.is_empty()) {
                    self.alert(format!(
                        "Một số clip lỗi:\n{}",
                        failures
                            .iter()
                            .take(8)
                            .map(|v| format!(
                                "{}: {}",
                                v["source"].as_str().unwrap_or(""),
                                v["error"].as_str().unwrap_or("")
                            ))
                            .collect::<Vec<_>>()
                            .join("\n")
                    ));
                }
                if let Some(first) = files.first() {
                    self.ui.editor.preview_path = Some(first.clone());
                    if p.name == "render_preview" {
                        let target = p.payload["clips"][0]["id"].as_u64();
                        if self
                            .ui
                            .editor
                            .selected_clip()
                            .is_some_and(|c| Some(c.id) == target)
                        {
                            self.ui.editor.current_playback = Some(first.clone());
                            self.ui.editor.masks_visible = false;
                            self.ui.video_texture = None;
                            self.playback_generation = self.playback.open(first.clone());
                            self.playback.play(true);
                        }
                    }
                    self.ui.editor.status = format!(
                        "Đã xuất {} MP4 đã xác minh{}\nFile đầu tiên: {}",
                        files.len(),
                        if value["cancelled"] == true {
                            " · đã hủy phần còn lại"
                        } else {
                            ""
                        },
                        first.display()
                    );
                }
            }
            "report" => {
                self.report_rows = serde_json::from_value(value["rows"].clone())?;
                self.ui.report_source = format!(
                    "Đang xem: {} · tải lúc {}",
                    PathBuf::from(p.forms.text("report.path"))
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    chrono::Local::now().format("%Y-%m-%d %H:%M:%S %:z")
                );
                self.ui.report_status = "Đã tổng hợp xong".into();
                self.ui.results.insert(
                    "report".into(),
                    format!(
                        "{} nhóm · {} lượt xem · {} click · {} đơn · {} hoa hồng",
                        self.report_rows.len(),
                        value["views"],
                        value["clicks"],
                        value["orders"],
                        value["commission"].as_str().unwrap_or("")
                    ),
                );
                self.report_page(0);
            }
            "glossary_load" => {
                self.ui
                    .forms
                    .text
                    .insert("glossary".into(), serde_json::to_string_pretty(&value)?);
            }
            "translate" | "voice" | "transcribe" => {
                if let Some(asset) = value.get("asset") {
                    let asset: douyin_storage::assets::AssetRef =
                        serde_json::from_value(asset.clone())?;
                    let kind = value["kind"].as_str().unwrap_or("subtitle");
                    let id = p.payload["clip_id"].as_u64();
                    let version = p.payload["version"].as_u64();
                    if let Some(id) = id
                        && self.asset_versions.get(&Self::asset_key(id, kind)).copied() == version
                        && let Some(clip) = self.ui.editor.clips.iter_mut().find(|c| c.id == id)
                    {
                        if kind == "voice" {
                            clip.edit.voice = asset.path.to_string_lossy().into();
                            clip.edit.voice_asset = Some(asset.clone());
                        } else {
                            clip.edit.subtitle = asset.path.to_string_lossy().into();
                            clip.edit.subtitle_asset = Some(asset.clone());
                        }
                        clip.revision += 1;
                    }
                    if p.name == "transcribe" {
                        self.ui
                            .forms
                            .text
                            .insert("translate.src".into(), asset.path.to_string_lossy().into());
                        self.ui.forms.text.insert(
                            "translate.dest".into(),
                            asset.path.with_extension("vi.srt").to_string_lossy().into(),
                        );
                    }
                    self.log(format!("Asset đã xác minh: {}", asset.path.display()));
                }
            }
            "channels" => {
                let rows: Vec<Value> = serde_json::from_value(value)?;
                self.ui.channels = rows
                    .into_iter()
                    .map(|channel| {
                        let fields =
                            douyin_integrations::channels::setting_fields(&channel["schema"]);
                        let values = fields
                            .iter()
                            .map(|f| (f.name.clone(), f.initial.clone()))
                            .collect();
                        let error = channel["schema_error"].as_str().unwrap_or("").into();
                        ChannelForm {
                            channel,
                            selected: false,
                            fields,
                            values,
                            enabled: Default::default(),
                            error,
                        }
                    })
                    .collect();
            }
            "prepare_publish" => self.modal = Some(Modal::Publish(value)),
            "reconcile" => {
                let submission = &value["submission"];
                let request: Value = serde_json::from_str(
                    submission["request_json"]
                        .as_str()
                        .context("Missing request JSON")?,
                )?;
                let expected: std::collections::HashSet<_> = request["integrations"]
                    .as_array()
                    .context("Missing targets")?
                    .iter()
                    .map(|r| r["id"].to_string())
                    .collect();
                let candidates = value["candidates"]
                    .as_array()
                    .context("Missing reconciliation candidates")?;
                let actual: std::collections::HashSet<_> = candidates
                    .iter()
                    .map(|r| r["integration_id"].to_string())
                    .collect();
                if expected == actual && candidates.len() == expected.len() {
                    let details = candidates
                        .iter()
                        .map(|r| format!("{} · {} · {}", r["id"], r["integration_id"], r["state"]))
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.modal = Some(Modal::Confirm {
                        message: format!(
                            "Các bài có cùng lịch, nội dung và kênh đích. Xác nhận thuộc lượt gửi này?\n{details}"
                        ),
                        action: Action::new("accept_reconciliation", value),
                    });
                } else {
                    self.ui.results.insert("reconcile".into(),"Chưa xác định đủ bài duy nhất cho các kênh. Kiểm tra trong Postiz trước khi cho phép gửi lại.".into());
                }
            }
            "publish" | "mark_not_sent" | "accept_reconciliation" => {
                self.ui
                    .results
                    .insert("publish".into(), serde_json::to_string_pretty(&value)?);
                self.rows("receipts", 0, true);
            }
            "run_queue" => {
                self.queue_totals.0 += value["done"].as_u64().unwrap_or(0);
                self.queue_totals.1 += value["failed"].as_u64().unwrap_or(0);
                self.ui.queue_summary = format!(
                    "Batch hiện tại · xong {} · lỗi {}",
                    self.queue_totals.0, self.queue_totals.1
                );
                let more = value["pending"].as_u64().unwrap_or(0) > 0
                    && (self.queue_totals.0 + self.queue_totals.1) < 500
                    && self.queue_active;
                if more {
                    self.rows("queue", 0, false);
                    self.submit("run_queue", Value::Null, None);
                } else {
                    self.queue_active = false;
                    self.rows("queue", 0, true);
                }
            }
            "enqueue" | "retry_failed" | "retry_selected" | "recover_queue" => {
                self.rows("queue", 0, true);
                self.log(serde_json::to_string(&value)?);
            }
            "load_secrets" => {
                if let Some(values) = value.as_object() {
                    for (key, value) in values {
                        if let Some(text) = value.as_str() {
                            self.ui.forms.text.insert(key.clone(), text.into());
                        }
                    }
                }
            }
            "preflight" => {
                let g = &value["geometry"];
                let mut text = format!(
                    "{} · Codec: {} · {} giây\nKích thước lưu trữ: {} × {}\nSAR: {} · Xoay ngược chiều kim đồng hồ: {}°\nKích thước hiển thị: {} × {}\nTỷ lệ hiển thị: {}\n\n",
                    value["label"].as_str().unwrap_or(""),
                    value["video_codec"].as_str().unwrap_or(""),
                    value["duration_seconds"],
                    value["width"],
                    value["height"],
                    g["sample_aspect_ratio"].as_str().unwrap_or(""),
                    g["rotation_ccw_degrees"],
                    g["display_width"],
                    g["display_height"],
                    g["display_aspect_ratio"].as_str().unwrap_or("")
                );
                if let Some(warnings) = value["warnings"].as_array() {
                    for warning in warnings {
                        text.push_str(warning.as_str().unwrap_or(""));
                        text.push('\n');
                    }
                }
                text.push_str(value["cta_hint"].as_str().unwrap_or(""));
                text.push('\n');
                text.push_str(value["note"].as_str().unwrap_or(""));
                self.ui.results.insert("preflight".into(), text);
            }
            _ => {
                self.ui
                    .results
                    .insert(p.name.clone(), serde_json::to_string_pretty(&value)?);
            }
        }
        Ok(())
    }

    fn dialog_completed(&mut self, p: &Pending, value: &Value, ctx: &egui::Context) -> Result<()> {
        let files: Vec<PathBuf> = serde_json::from_value(value["files"].clone())?;
        let key = value["key"].as_str().context("Missing dialog field")?;
        let Some(first) = files.first() else {
            if key == "save_project" {
                self.after_dialog_save = None;
                self.closing = false;
            }
            return Ok(());
        };
        match key {
            "import" => {
                self.submit("import", json!({"files":files}), None);
            }
            "open_project" => {
                self.ui.editor.status =
                    format!("Đang đọc {}… Chỉnh sửa hiện tại được giữ.", first.display());
                self.submit("load_project", json!({"path":first}), None);
            }
            "save_project" => {
                let after = self.after_dialog_save.take();
                self.start_save(first.clone(), after);
            }
            "editor.output" => self.ui.editor.output = first.to_string_lossy().into(),
            "editor.subtitle" | "editor.voice" => {
                let id = p.payload["clip_id"].as_u64();
                if let Some(clip) = self.ui.editor.clips.iter_mut().find(|c| Some(c.id) == id) {
                    let kind = if key == "editor.voice" {
                        "voice"
                    } else {
                        "subtitle"
                    };
                    let id = clip.id;
                    if kind == "voice" {
                        clip.edit.voice = first.to_string_lossy().into();
                        clip.edit.voice_asset = None;
                    } else {
                        clip.edit.subtitle = first.to_string_lossy().into();
                        clip.edit.subtitle_asset = None;
                    }
                    clip.revision += 1;
                    self.invalidate_asset(id, kind);
                }
            }
            _ => {
                self.ui
                    .forms
                    .text
                    .insert(key.into(), first.to_string_lossy().into());
                if key == "report.path" {
                    self.action(Action::new("report_path_changed", Value::Null), ctx)?;
                }
            }
        }
        Ok(())
    }

    fn apply_smoke_seed(&mut self, p: &Pending, value: &Value, ctx: &egui::Context) -> Result<()> {
        let root = PathBuf::from(value["root"].as_str().context("Missing fixture root")?);
        let files: Vec<PathBuf> = serde_json::from_value(value["files"].clone())?;
        self.ui.editor.import(&files);
        self.ui.editor.rights = true;
        self.ui.editor.output = root.join("exports").to_string_lossy().into();
        if let Some(clip) = self.ui.editor.clips.first_mut() {
            clip.edit.cta = "Phòng nhỏ vẫn gọn gàng · xem sản phẩm trong trang kênh".into();
            clip.edit.source_url = "local://synthetic-owned-fixture".into();
        }
        for (key, path) in [
            ("download.folder", root.join("downloads")),
            ("subtitle.file", files[0].clone()),
            ("translate.src", root.join("phụ-đề.srt")),
            ("translate.dest", root.join("phụ-đề-vi.srt")),
            ("publish.file", files[0].clone()),
            ("delivery.file", files[0].clone()),
            ("voice.dest", root.join("giọng-việt.wav")),
            ("batch.source", root.clone()),
            ("batch.output", root.join("exports")),
        ] {
            self.ui
                .forms
                .text
                .insert(key.into(), path.to_string_lossy().into());
        }
        for (key, text) in [
            ("download.urls", "https://v.douyin.com/synthetic-example"),
            ("download.creator", "Nguồn tự tạo để kiểm thử"),
            ("download.evidence", "Video synthetic do bài kiểm thử tạo"),
            ("source.url", "local://synthetic-owned-fixture"),
            ("source.platforms", "youtube,facebook"),
            ("product.name", "Sản phẩm kiểm thử"),
            ("product.niche", "Gia dụng"),
            ("product.url", "https://example.com/affiliate"),
            ("product.campaign", "B"),
            (
                "translate.context",
                "Video gia dụng · ngữ cảnh kiểm thử offline",
            ),
            (
                "voice.text",
                "Xin chào, đây là lời thoại kiểm thử tiếng Việt.",
            ),
            (
                "publish.caption",
                "Nguồn: video tự tạo · khai báo affiliate",
            ),
            ("delivery.credit", "Nguồn: video tự tạo · affiliate"),
        ] {
            self.ui.forms.text.insert(key.into(), text.into());
        }
        let source_rows:Vec<_>=(1..=50).map(|i|json!({"id":i,"niche":"Gia dụng","score":70.0,"url":format!("local://synthetic-source-{i}"),"creator":"Tác giả","downloaded_file":files[(i as usize-1)%files.len()]})).collect();
        let product_rows:Vec<_>=(1..=50).map(|i|json!({"id":i,"niche":"Gia dụng","name":format!("Sản phẩm {i}"),"campaign":"B","affiliate_url":"https://example.com/affiliate"})).collect();
        let queue_rows:Vec<_>=(1..=50).map(|i|json!({"id":i,"source_file":format!("clip-{i:02}.mp4"),"status":if i%3==0{"failed"}else{"done"},"attempts":1,"result_path":root.join(format!("exports/clip-{i:02}.mp4")),"error":if i%3==0{"Lỗi kiểm thử có thể thử lại"}else{""}})).collect();
        let receipt_rows:Vec<_>=(1..=50).map(|i|json!({"id":format!("synthetic-{i:03}"),"status":"unknown","provider_ids":[],"scheduled_at":self.ui.forms.text("publish.when"),"updated_at":"2026-12-11T00:00:00+00:00","error":"Receipt synthetic · không có bài đăng từ xa"})).collect();
        for (key, rows) in [
            ("sources", source_rows.clone()),
            ("downloads", source_rows),
            ("products", product_rows),
            ("queue", queue_rows),
            ("receipts", receipt_rows),
        ] {
            self.ui.tables.insert(
                key.into(),
                model::TablePage {
                    rows,
                    page: 0,
                    has_next: true,
                    loading: false,
                    status: "50 dòng kiểm thử · phân trang".into(),
                    selected: Some(0),
                },
            );
        }
        self.ui.queue_summary = "Dữ liệu kiểm thử · chờ 0 · đang chạy 0 · xong 34 · lỗi 16".into();
        let mut report_forms = self.ui.forms.clone();
        report_forms.text.insert(
            "report.path".into(),
            value["report_path"]
                .as_str()
                .context("Missing report path")?
                .into(),
        );
        let report = Pending {
            name: "report".into(),
            key: p.key.clone(),
            token: p.token,
            payload: Value::Null,
            forms: report_forms,
            snapshot: None,
            after_save: None,
        };
        self.completed(&report, value["report"].clone(), ctx)?;
        let preflight = Pending {
            name: "preflight".into(),
            key: p.key.clone(),
            token: p.token,
            payload: Value::Null,
            forms: p.forms.clone(),
            snapshot: None,
            after_save: None,
        };
        self.completed(&preflight, value["preflight"].clone(), ctx)?;
        let channel = json!({"id":"synthetic-youtube","name":"YouTube kiểm thử","identifier":"youtube","schema":{"type":"object","required":["title"],"properties":{"title":{"type":"string","title":"Tiêu đề"},"privacy_level":{"type":"string","enum":["public","private","unlisted"]},"count":{"type":["integer","null"]},"selfDeclaredMadeForKids":{"type":"boolean"}}}});
        let fields = douyin_integrations::channels::setting_fields(&channel["schema"]);
        let values = fields
            .iter()
            .map(|field| (field.name.clone(), field.initial.clone()))
            .collect();
        self.ui.channels = vec![ChannelForm {
            channel,
            selected: false,
            fields,
            values,
            enabled: Default::default(),
            error: String::new(),
        }];
        if let Some(font) = value["font"].as_str() {
            let bytes = base64::engine::general_purpose::STANDARD.decode(font)?;
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk".into(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("cjk".into());
            ctx.set_fonts(fonts);
        }
        self.open_current();
        self.playback.play(true);
        if let Some(smoke) = self.native_smoke.as_mut() {
            smoke.ready = true;
        }
        Ok(())
    }

    fn modal_ui(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        let mut choice = 0;
        let title = match &modal {
            Modal::Dirty { .. } => "Project có chỉnh sửa chưa lưu",
            Modal::CancelJobs { .. } => "Tác vụ đang hoạt động",
            Modal::Publish(_) => "Xác nhận lịch đăng",
            Modal::Confirm { .. } => "Xác nhận",
        };
        egui::Modal::new(egui::Id::new("review-modal")).show(ctx,|ui|{
            ui.set_max_width((ctx.content_rect().width()-40.0).clamp(280.0,620.0));ui.heading(title);
            match &modal{
                Modal::Dirty{..}=>{ui.label("Lưu project trước khi tiếp tục? Nếu có chỉnh sửa mới trong lúc lưu, ứng dụng sẽ yêu cầu quyết định lại.");ui.horizontal_wrapped(|ui|{if ui.button("Lưu").clicked(){choice=1;}
                    if ui.button("Bỏ thay đổi").clicked(){choice=2;}
                    if ui.button("Hủy").clicked(){choice=3;}});}
                Modal::CancelJobs{..}=>{ui.label("Hủy các tác vụ và đóng sau khi xử lý dừng an toàn?");ui.horizontal_wrapped(|ui|{if ui.button("Hủy tác vụ và đóng").clicked(){choice=1;}
                    if ui.button("Tiếp tục làm việc").clicked(){choice=3;}});}
                Modal::Publish(envelope)=>{let request=&envelope["request"];ui.label(format!("Lịch: {} · {} kênh",request["scheduled_at"].as_str().unwrap_or(""),request["integrations"].as_array().map_or(0,Vec::len)));let review=format!("Video: {}\n\nNội dung:\n{}\n\nKênh đích và cấu hình sẽ gửi:\n{}",request["asset"]["path"].as_str().unwrap_or(""),request["caption"].as_str().unwrap_or(""),envelope["review_details"].as_str().unwrap_or(""));egui::ScrollArea::both().id_salt("publish-review-settings").max_height((ctx.content_rect().height()-220.0).clamp(100.0,380.0)).show(ui,|ui|{ui.monospace(review);});ui.label("API sẽ upload và tạo lịch thực sau khi xác nhận.");ui.horizontal_wrapped(|ui|{if ui.button("Xác nhận và lên lịch").clicked(){choice=1;}
                    if ui.button("Hủy").clicked(){choice=3;}});}
                Modal::Confirm{message,..}=>{egui::ScrollArea::vertical().id_salt("confirmation-details").max_height((ctx.content_rect().height()-180.0).clamp(100.0,400.0)).show(ui,|ui|{ui.label(message);});ui.horizontal_wrapped(|ui|{if ui.button("Xác nhận").clicked(){choice=1;}
                    if ui.button("Hủy").clicked(){choice=3;}});}
            }
        });
        self.resolve_modal(choice, modal, ctx);
    }
    fn resolve_modal(&mut self, choice: i32, modal: Modal, ctx: &egui::Context) {
        match (choice, modal) {
            (0, modal) => self.modal = Some(modal),
            (1, Modal::Dirty { goal, .. }) => self.save_project(Some(goal)),
            (2, Modal::Dirty { goal, decision }) => {
                if self.ui.editor.payload() == decision {
                    self.apply_goal(goal);
                } else {
                    self.request_goal(goal);
                }
            }
            (1, Modal::CancelJobs { snapshot }) => {
                self.runtime.cancel_all();
                self.queue_active = false;
                self.playback.play(false);
                self.closing = true;
                self.close_preferences = false;
                self.ui.editor.status = "Đang dừng tác vụ an toàn trước khi đóng…".into();
                self.close_snapshot = Some(snapshot);
            }
            (1, Modal::Publish(request)) => {
                self.submit("publish", request, None);
            }
            (1, Modal::Confirm { action, .. }) => {
                if let Err(error) = self.action(action, ctx) {
                    self.alert(error.to_string());
                }
            }
            _ => {
                self.ui.editor.status = "Đã dừng chuyển/đóng; chỉnh sửa hiện tại được giữ.".into();
                self.closing = false;
            }
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        if !self.initialized {
            self.initialized = true;
            self.submit("initialize", Value::Null, None);
        }
        self.poll(ctx);
        for event in ctx.input(|input| input.events.clone()) {
            if let egui::Event::Screenshot {
                image, user_data, ..
            } = event
            {
                let capture = self
                    .native_smoke
                    .as_ref()
                    .filter(|smoke| smoke.ready_to_capture())
                    .and_then(|smoke| {
                        user_data
                            .data
                            .as_ref()
                            .and_then(|data| data.downcast_ref::<usize>())
                            .filter(|index| **index == smoke.index)
                            .map(|index| (*index, smoke.filename(*index)))
                    });
                if let Some((_index, path)) = capture {
                    if let Some(smoke) = self.native_smoke.as_mut() {
                        smoke.take_capture();
                    }
                    let bytes: Vec<u8> = image
                        .pixels
                        .iter()
                        .flat_map(|pixel| pixel.to_array())
                        .collect();
                    self.submit("save_screenshot",json!({"path":path,"width":image.width(),"height":image.height(),"rgba":base64::engine::general_purpose::STANDARD.encode(bytes)}),None);
                }
            }
        }
        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            let position = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);
            self.ui.forms.text.insert("window.geometry".into(),json!({"width":rect.width(),"height":rect.height(),"x":position.map(|p|p.x),"y":position.map(|p|p.y)}).to_string());
        }
        self.ui.channels_busy = self.pending.values().any(|p| p.name == "channels");
        self.ui.publication_busy = self.publication_busy();
        theme::apply(ctx, self.ui.forms.flag("appearance.light"));
        let mut actions = Vec::new();
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Paste(text) = event
                && self.paste_download
            {
                self.ui.forms.text.insert("download.urls".into(), text);
                self.paste_download = false;
            }
        }
        for file in ctx.input(|i| i.raw.dropped_files.clone()) {
            if let Some(path) = file.path {
                actions.push(Action::new("import_files", json!({"files":[path]})));
            }
        }
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            if self.native_smoke.is_some() {
                ui.colored_label(
                    egui::Color32::YELLOW,
                    "KIỂM THỬ TỔNG HỢP · không gọi dịch vụ · audio null, chưa nghiệm thu loa thực",
                );
            }
            ui.horizontal_wrapped(|ui| {
                let active = self
                    .ui
                    .task_records
                    .iter()
                    .filter(|r| r.state.active())
                    .count();
                ui.label(if active == 0 {
                    "● Sẵn sàng".into()
                } else {
                    format!("● {active} đang xử lý")
                });
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.ui.search)
                        .hint_text("Tìm chức năng · Ctrl+K")
                        .id(egui::Id::new("page-search")),
                );
                if search.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    match search::navigate(&self.ui.search) {
                        Ok((_, Some(page))) => actions.push(Action::new("navigate", json!(page))),
                        Ok((query, None)) if !query.is_empty() => {
                            self.log(format!("Không tìm thấy chức năng: {query}"))
                        }
                        Ok(_) => {}
                        Err(error) => self.alert(error.to_string()),
                    }
                }
                if ui
                    .button(if self.ui.forms.flag("appearance.light") {
                        "◐ Tối"
                    } else {
                        "☀ Sáng"
                    })
                    .clicked()
                {
                    let light = !self.ui.forms.flag("appearance.light");
                    self.ui.forms.flags.insert("appearance.light".into(), light);
                    actions.push(Action::new("preferences", Value::Null));
                }
                ui.toggle_value(&mut self.ui.show_logs, "Nhật ký");
                ui.toggle_value(&mut self.ui.show_tasks, "Tác vụ");
            });
        });
        egui::SidePanel::left("navigation")
            .resizable(true)
            .default_width(190.0)
            .show(ctx, |ui| {
                ui.heading("◉ DOUYINHEHE");
                ui.small("DESKTOP CREATOR WORKSPACE");
                ui.add_space(16.0);
                for (index, name) in PAGES.iter().enumerate() {
                    if ui.selectable_label(self.ui.page == index, *name).clicked() {
                        actions.push(Action::new("navigate", json!(index)));
                    }
                }
                ui.add_space(20.0);
                ui.small("Nội dung được cấp phép · Xử lý cục bộ");
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_enabled_ui(!self.closing, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("page", self.ui.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        pages::show(ui, &mut self.ui, &mut actions);
                    });
            });
        });
        if self.ui.show_tasks {
            egui::Window::new("Tác vụ")
                .open(&mut self.ui.show_tasks)
                .default_size([650.0, 350.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(300.0)
                        .show(ui, |ui| {
                            for record in &self.ui.task_records {
                                ui.horizontal(|ui| {
                                    ui.label(format!(
                                        "{} · {:?} · {}",
                                        record.title, record.state, record.progress
                                    ));
                                    if record.state.active() && ui.button("Hủy").clicked() {
                                        self.runtime.cancel(&record.id);
                                    }
                                });
                            }
                        });
                    if ui.button("Hủy tất cả").clicked() {
                        self.runtime.cancel_all();
                        self.queue_active = false;
                    }
                });
        }
        if self.ui.show_logs {
            egui::Window::new("Nhật ký đã che thông tin nhạy cảm")
                .open(&mut self.ui.show_logs)
                .default_size([750.0, 350.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &self.ui.log_lines {
                                ui.label(line);
                            }
                        });
                });
        }
        if let Some(error) = self.ui.alert.clone() {
            egui::Modal::new(egui::Id::new("error-modal")).show(ctx, |ui| {
                ui.set_max_width(650.0);
                ui.heading("Thông báo");
                ui.label(error);
                if ui.button("Đóng").clicked() {
                    self.ui.alert = None;
                }
            });
        }
        self.modal_ui(ctx);
        for action in actions {
            if let Err(error) = self.action(action, ctx) {
                self.alert(format!("{error:#}"));
            }
        }
        let filters = (
            self.ui.forms.text("batch.status").into(),
            self.ui.forms.text("receipts.status").into(),
            self.ui.forms.text("receipts.search").into(),
        );
        if filters.0 != self.previous_filters.0 {
            self.rows("queue", 0, true);
        }
        if filters.1 != self.previous_filters.1 || filters.2 != self.previous_filters.2 {
            self.rows("receipts", 0, true);
        }
        self.previous_filters = filters;
        let shortcuts = ctx.input(|i| {
            if self.modal.is_some() || self.ui.alert.is_some() {
                return (None, false, false);
            }
            let mut page = None;
            for (key, index) in [
                (egui::Key::Num1, 1),
                (egui::Key::Num2, 2),
                (egui::Key::Num3, 3),
                (egui::Key::Num4, 7),
                (egui::Key::Num5, 5),
            ] {
                if i.modifiers.ctrl && i.key_pressed(key) {
                    page = Some(index);
                }
            }
            (
                page,
                i.modifiers.ctrl && i.key_pressed(egui::Key::K),
                i.modifiers.ctrl && i.key_pressed(egui::Key::L),
            )
        });
        if let Some(page) = shortcuts.0 {
            self.ui.page = page;
            self.load_page(page);
        }
        if shortcuts.1 {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("page-search")));
        }
        if shortcuts.2 {
            self.ui.page = 1;
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("download.urls")));
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_ready {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.modal.is_none() && !self.save_active && !self.closing {
                self.request_goal(Goal::Close);
            }
        }
        native_smoke::NativeSmoke::tick(self, ctx);
        if self.close_ready {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(if self.ui.playback_playing {
            16
        } else {
            30
        }));
    }
}
impl eframe::App for DesktopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}
fn decode_image(value: &Value) -> Result<([usize; 2], Vec<u8>)> {
    let w = value["width"].as_u64().context("Missing image width")? as usize;
    let h = value["height"].as_u64().context("Missing image height")? as usize;
    let rgba = base64::engine::general_purpose::STANDARD
        .decode(value["rgba"].as_str().context("Missing image bytes")?)?;
    if w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) {
        anyhow::bail!("Image dimensions do not match pixels");
    }
    Ok(([w, h], rgba))
}
pub fn run() -> Result<()> {
    let scale = douyinhehe_desktop_spike::configured_scale()?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0]),
        renderer: renderer(),
        ..Default::default()
    };
    eframe::run_native(
        "Douyinhehe Studio · Rust",
        options,
        Box::new(move |creation| {
            if let Some(scale) = scale {
                creation.egui_ctx.set_zoom_factor(scale);
            }
            Ok(Box::new(DesktopApp::new(false)))
        }),
    )
    .map_err(|error| anyhow::anyhow!("Native GUI failed: {error}"))
}
pub fn smoke_test() -> Result<()> {
    let ctx = egui::Context::default();
    if let Some(scale) = douyinhehe_desktop_spike::configured_scale()? {
        ctx.set_zoom_factor(scale);
    }
    let mut app = DesktopApp::new(true);
    app.initialized = true;
    for theme in [false, true] {
        app.ui.forms.flags.insert("appearance.light".into(), theme);
        for (page, name) in PAGES.iter().enumerate() {
            app.ui.page = page;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1080.0, 700.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.ui(ctx),
            );
            if output.shapes.is_empty() {
                anyhow::bail!("Page {} rendered no content", name);
            }
        }
    }
    Ok(())
}

/// Open a real native window and save 54 populated page/theme/size captures.
/// Uses synthetic media and a visibly marked null audio sink; no live account,
/// publishing request, original Python module or user database is invoked.
pub fn native_smoke_test() -> Result<()> {
    let scale = douyinhehe_desktop_spike::configured_scale()?;
    let fixtures = tempfile::Builder::new()
        .prefix("douyin-rust-gui-")
        .tempdir()?;
    let output = std::env::var_os("UI_AUDIT_SCREENSHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("douyinhehe-rust-ui-audit"));
    std::fs::create_dir_all(&output)?;
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let mut app = DesktopApp::new(true);
    app.initialized = true;
    app.logger = logs::LogWriter::new(fixtures.path().to_owned());
    let logger = app.logger.clone();
    app.native_smoke = Some(native_smoke::NativeSmoke::new(
        output.clone(),
        result.clone(),
    ));
    app.submit("smoke_seed", json!({"root":fixtures.path()}), None);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1080.0, 700.0]),
        renderer: renderer(),
        ..Default::default()
    };
    eframe::run_native(
        "Douyinhehe Rust · kiểm thử native",
        options,
        Box::new(move |creation| {
            if let Some(scale) = scale {
                creation.egui_ctx.set_zoom_factor(scale);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| anyhow::anyhow!("Native GUI smoke failed: {error}"))?;
    logger.flush()?;
    if *result
        .lock()
        .map_err(|_| anyhow::anyhow!("Native capture result poisoned"))?
        != Some(true)
    {
        anyhow::bail!("Native GUI capture did not complete");
    }
    let mut captures = Vec::new();
    for index in 0..native_smoke::NativeSmoke::TOTAL {
        let theme = if index / 27 == 0 { "dark" } else { "light" };
        let page = index % 9;
        let size = (index / 9) % 3;
        let file = output.join(format!(
            "page-{page}-{}-{theme}-{}.png",
            PAGES[page].replace([' ', '·'], "-"),
            ["1080x700", "1280x720", "1450x900"][size]
        ));
        let (width, height) = image::image_dimensions(&file)?;
        if std::fs::metadata(&file)?.len() < 1024 {
            anyhow::bail!(
                "Native screenshot is unexpectedly empty: {}",
                file.display()
            );
        }
        captures.push(json!({"file":file.file_name().map(|name|name.to_string_lossy().into_owned()),"page":PAGES[page],"theme":theme,"pixel_width":width,"pixel_height":height}));
    }
    std::fs::write(
        output.join("summary.json"),
        serde_json::to_vec_pretty(
            &json!({"captures":captures,"requested_logical_scale":scale.unwrap_or(1.0),"scope":"Synthetic native GUI rendering and embedded playback; no live services; null audio is not audible hardware acceptance","python_application_fallback":false}),
        )?,
    )?;
    Ok(())
}
fn renderer() -> eframe::Renderer {
    #[cfg(windows)]
    {
        eframe::Renderer::Wgpu
    }
    #[cfg(not(windows))]
    {
        eframe::Renderer::Glow
    }
}

#[cfg(test)]
mod tests;
