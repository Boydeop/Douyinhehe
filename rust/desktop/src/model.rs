use douyin_media::{EditPreset, MaskRegion};
use douyin_storage::assets::AssetRef;
use douyin_storage::projects::{ProjectDocument, ProjectVersions};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

pub const PAGES: [&str; 9] = [
    "Khám phá",
    "Tải Douyin",
    "Studio chỉnh sửa",
    "Phụ đề · Dịch",
    "Affiliate",
    "Lên lịch",
    "Cài đặt",
    "Hàng đợi batch",
    "Kiểm tra video",
];
pub const FORMATS: [(&str, [u32; 2]); 4] = [
    ("Dọc · 9:16 · 720p (máy yếu)", [720, 1280]),
    ("Dọc · 9:16 · 1080p", [1080, 1920]),
    ("Ngang · 16:9 · 720p", [1280, 720]),
    ("Vuông · 1:1 · 720p", [720, 720]),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClipEdit {
    pub output_size: [u32; 2],
    pub fit_mode: String,
    pub mask_mode: String,
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub trim_start: f64,
    pub trim_end: f64,
    pub masks: Vec<MaskRegion>,
    pub cta: String,
    pub source_url: String,
    pub subtitle: String,
    pub voice: String,
    pub subtitle_asset: Option<AssetRef>,
    pub voice_asset: Option<AssetRef>,
}
impl Default for ClipEdit {
    fn default() -> Self {
        Self {
            output_size: [720, 1280],
            fit_mode: "crop".into(),
            mask_mode: "blur".into(),
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            trim_start: 0.0,
            trim_end: 0.0,
            masks: Vec::new(),
            cta: String::new(),
            source_url: String::new(),
            subtitle: String::new(),
            voice: String::new(),
            subtitle_asset: None,
            voice_asset: None,
        }
    }
}
impl ClipEdit {
    pub fn from_project_value(value: &Value) -> anyhow::Result<Self> {
        let mut value = douyin_storage::projects::normalize_clip_state(value)?;
        let empty = value["masks"].as_array().is_some_and(Vec::is_empty);
        if empty && !matches!(value["mask_mode"].as_str(), Some("blur" | "solid")) {
            value["mask_mode"] = json!("blur");
        }
        if let Some(masks) = value["masks"].as_array_mut() {
            for mask in masks {
                for key in ["x", "y", "width", "height"] {
                    if let Some(boolean) = mask[key].as_bool() {
                        mask[key] = json!(if boolean { 1.0 } else { 0.0 });
                    }
                }
            }
        }
        Ok(serde_json::from_value(value)?)
    }
    pub fn preset(&self) -> EditPreset {
        EditPreset {
            width: self.output_size[0],
            height: self.output_size[1],
            fit: self.fit_mode.clone(),
            brightness: self.brightness,
            contrast: self.contrast,
            saturation: self.saturation,
            trim_start: self.trim_start,
            trim_end: (self.trim_end != 0.0).then_some(self.trim_end),
            cta: self.cta.trim().into(),
            original_url: self.source_url.trim().into(),
            subtitle: (!self.subtitle.trim().is_empty()).then(|| PathBuf::from(&self.subtitle)),
            narration: (!self.voice.trim().is_empty()).then(|| PathBuf::from(&self.voice)),
            masks: self
                .masks
                .iter()
                .cloned()
                .map(|mut m| {
                    m.mode = self.mask_mode.clone();
                    m
                })
                .collect(),
            subtitle_asset: self.subtitle_asset.clone(),
            narration_asset: self.voice_asset.clone(),
            ..Default::default()
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    pub path: PathBuf,
    pub edit: ClipEdit,
    pub revision: u64,
    #[serde(skip)]
    pub raw_mask_values: Option<Vec<Value>>,
    #[serde(skip)]
    pub raw_mask_mode: Option<Value>,
}
impl Clip {
    pub fn project_state(&self) -> Value {
        let mut value = json!(self.edit);
        if let Some(mode) = &self.raw_mask_mode
            && self.edit.masks.is_empty()
        {
            value["mask_mode"] = mode.clone();
        }
        if let Some(previous) = &self.raw_mask_values
            && let Some(current) = value["masks"].as_array_mut()
        {
            for (index, mask) in current.iter_mut().enumerate() {
                if let Some(original) = previous.get(index) {
                    let same = ["x", "y", "width", "height"].into_iter().all(|key| {
                        let old = original[key]
                            .as_f64()
                            .or_else(|| original[key].as_bool().map(|b| if b { 1.0 } else { 0.0 }));
                        old == mask[key].as_f64()
                    });
                    if same && mask["mode"] == original["mode"] {
                        *mask = original.clone();
                    }
                }
            }
        }
        value
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Forms {
    pub text: BTreeMap<String, String>,
    pub flags: BTreeMap<String, bool>,
    pub numbers: BTreeMap<String, f64>,
}
impl Forms {
    pub fn text(&self, key: &str) -> &str {
        self.text.get(key).map_or("", String::as_str)
    }
    pub fn flag(&self, key: &str) -> bool {
        self.flags.get(key).copied().unwrap_or(false)
    }
    pub fn number(&self, key: &str) -> f64 {
        self.numbers.get(key).copied().unwrap_or(0.0)
    }
    pub fn initial() -> Self {
        let mut f = Self::default();
        let home = douyin_storage::user_data_dir();
        for (k, v) in [
            ("research.niche", "Gia dụng"),
            ("download.mode", "auto"),
            ("download.creator", ""),
            (
                "download.platforms",
                "facebook,tiktok,youtube,instagram,threads",
            ),
            ("subtitle.model", "small"),
            ("translate.model", "gemini-3.1-flash-lite"),
            ("translate.niche", "Gia dụng"),
            ("voice.engine", "system"),
            ("postiz.url", "https://api.postiz.com/public/v1"),
            ("publish.when", ""),
            ("delivery.platform", "youtube"),
            ("batch.status", ""),
            ("receipts.status", ""),
            ("glossary", "{}"),
        ] {
            f.text.insert(k.into(), v.into());
        }
        for (k, p) in [
            ("download.folder", home.join("downloads")),
            ("editor.output", home.join("exports")),
            ("voice.dest", home.join("voice.wav")),
            ("batch.output", home.join("exports")),
        ] {
            f.text.insert(k.into(), p.to_string_lossy().into());
        }
        for key in ["visual", "engagement", "product", "legibility", "freshness"] {
            f.numbers.insert(format!("research.{key}"), 70.0);
        }
        f.text.insert(
            "publish.when".into(),
            (chrono::Local::now() + chrono::Duration::days(1)).to_rfc3339(),
        );
        f.numbers.insert("download.max".into(), 50.0);
        f.numbers.insert("cpu.threads".into(), 2.0);
        f
    }
}

#[derive(Default, Clone)]
pub struct TablePage {
    pub rows: Vec<Value>,
    pub page: usize,
    pub has_next: bool,
    pub loading: bool,
    pub status: String,
    pub selected: Option<usize>,
}
#[derive(Clone)]
pub struct ChannelForm {
    pub channel: Value,
    pub selected: bool,
    pub fields: Vec<douyin_integrations::channels::SettingField>,
    pub values: serde_json::Map<String, Value>,
    pub enabled: HashSet<String>,
    pub error: String,
}

pub struct EditorModel {
    pub clips: Vec<Clip>,
    pub selected: Option<usize>,
    pub next_id: u64,
    pub output: String,
    pub rights: bool,
    pub project_path: Option<PathBuf>,
    pub versions: ProjectVersions,
    pub status: String,
    pub inspector: usize,
    pub split_ratio: f32,
    pub masks_visible: bool,
    pub mask_frame: Option<egui_image::Image>,
    pub drag_start: Option<[f32; 2]>,
    pub preview_path: Option<PathBuf>,
    pub current_playback: Option<PathBuf>,
}
pub mod egui_image {
    pub struct Image {
        pub token: u64,
        pub clip_id: u64,
        pub geometry: ([u32; 2], String),
    }
}
impl EditorModel {
    pub fn new(output: String) -> Self {
        let mut v = Self {
            clips: Vec::new(),
            selected: None,
            next_id: 1,
            output,
            rights: false,
            project_path: None,
            versions: ProjectVersions::new(json!({})),
            status: "Project chưa lưu".into(),
            inspector: 0,
            split_ratio: 0.55,
            masks_visible: false,
            mask_frame: None,
            drag_start: None,
            preview_path: None,
            current_playback: None,
        };
        v.versions = ProjectVersions::new(v.payload());
        v
    }
    pub fn payload(&self) -> Value {
        json!({"clips":self.clips.iter().map(|c|json!({"path":c.path,"state":c.project_state()})).collect::<Vec<_>>(),"output_folder":self.output})
    }
    pub fn dirty(&mut self) -> bool {
        let p = self.payload();
        self.versions.is_dirty(p)
    }
    pub fn selected_clip(&self) -> Option<&Clip> {
        self.selected.and_then(|i| self.clips.get(i))
    }
    pub fn selected_clip_mut(&mut self) -> Option<&mut Clip> {
        self.selected.and_then(|i| self.clips.get_mut(i))
    }
    pub fn import(&mut self, paths: &[PathBuf]) {
        for path in paths {
            if !self.clips.iter().any(|c| c.path == *path) {
                self.clips.push(Clip {
                    id: self.next_id,
                    path: path.clone(),
                    edit: ClipEdit::default(),
                    revision: 0,
                    raw_mask_values: None,
                    raw_mask_mode: None,
                });
                self.next_id += 1;
            }
        }
        if self.selected.is_none() && !self.clips.is_empty() {
            self.selected = Some(0);
        }
    }
    pub fn apply(&mut self, document: ProjectDocument, path: PathBuf) -> anyhow::Result<()> {
        let clips: Vec<_> = document
            .clips
            .into_iter()
            .map(|(path, state)| {
                let edit = ClipEdit::from_project_value(&state)?;
                let raw_masks = state["masks"].as_array().cloned();
                let raw_mode = (edit.masks.is_empty()
                    && !matches!(state["mask_mode"].as_str(), Some("blur" | "solid")))
                .then(|| state["mask_mode"].clone());
                Ok((path, edit, raw_masks, raw_mode))
            })
            .collect::<anyhow::Result<_>>()?;
        self.clips.clear();
        for (path, edit, raw_mask_values, raw_mask_mode) in clips {
            self.clips.push(Clip {
                id: self.next_id,
                path,
                edit,
                revision: 0,
                raw_mask_values,
                raw_mask_mode,
            });
            self.next_id += 1;
        }
        self.selected = (!self.clips.is_empty()).then_some(0);
        if let Some(clip) = self.selected_clip_mut() {
            clip.raw_mask_mode = None;
        }
        if !document.output_folder.is_empty() {
            self.output = document.output_folder;
        }
        self.project_path = Some(path);
        self.versions = ProjectVersions::new(self.payload());
        self.mask_frame = None;
        self.preview_path = None;
        Ok(())
    }
}

pub type Tables = HashMap<String, TablePage>;

pub struct UiState {
    pub page: usize,
    pub search: String,
    pub forms: Forms,
    pub editor: EditorModel,
    pub tables: Tables,
    pub channels: Vec<ChannelForm>,
    pub channels_busy: bool,
    pub publication_busy: bool,
    pub results: BTreeMap<String, String>,
    pub report_source: String,
    pub report_status: String,
    pub queue_summary: String,
    pub video_texture: Option<eframe::egui::TextureHandle>,
    pub mask_texture: Option<eframe::egui::TextureHandle>,
    pub cta_texture: Option<eframe::egui::TextureHandle>,
    pub mask_path: String,
    pub cta_feedback: String,
    pub playback_position: f64,
    pub playback_duration: f64,
    pub playback_playing: bool,
    pub seek: f64,
    pub seek_dragging: bool,
    pub volume: f32,
    pub show_tasks: bool,
    pub show_logs: bool,
    pub log_lines: Vec<String>,
    pub task_records: Vec<douyin_runtime::JobRecord>,
    pub alert: Option<String>,
}
impl UiState {
    pub fn new() -> Self {
        let mut forms = Forms::initial();
        forms
            .text
            .insert("postiz.url".into(), "https://api.postiz.com".into());
        forms.text.insert(
            "source.platforms".into(),
            "facebook,tiktok,youtube,instagram,threads".into(),
        );
        let output = forms.text("editor.output").into();
        Self {
            page: 0,
            search: String::new(),
            editor: EditorModel::new(output),
            forms,
            tables: HashMap::new(),
            channels: Vec::new(),
            channels_busy: false,
            publication_busy: false,
            results: BTreeMap::new(),
            report_source: "Chưa có báo cáo đang xem".into(),
            report_status: "Chưa chọn CSV".into(),
            queue_summary: "Chưa tải số liệu hàng đợi".into(),
            video_texture: None,
            mask_texture: None,
            cta_texture: None,
            mask_path: String::new(),
            cta_feedback: "0/140 ký tự".into(),
            playback_position: 0.0,
            playback_duration: 0.0,
            playback_playing: false,
            seek: 0.0,
            seek_dragging: false,
            volume: 0.6,
            show_tasks: false,
            show_logs: false,
            log_lines: Vec::new(),
            task_records: Vec::new(),
            alert: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Action {
    pub name: String,
    pub payload: Value,
}
impl Action {
    pub fn new(name: &str, payload: Value) -> Self {
        Self {
            name: name.into(),
            payload,
        }
    }
}
