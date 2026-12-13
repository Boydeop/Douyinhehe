use crate::model::{Action, ChannelForm, FORMATS, Forms, TablePage, UiState};
use chrono::{TimeZone, Timelike};
use douyin_integrations::channels::FieldKind;
use eframe::egui::{self, Color32, RichText, Ui};
use serde_json::{Value, json};

fn action(actions: &mut Vec<Action>, name: &str, payload: Value) {
    actions.push(Action::new(name, payload));
}
fn button(ui: &mut Ui, label: &str, actions: &mut Vec<Action>, name: &str) {
    if ui.button(label).clicked() {
        action(actions, name, Value::Null);
    }
}
fn title(ui: &mut Ui, label: &str) {
    ui.add_space(8.0);
    ui.heading(label);
    ui.separator();
}
pub fn field(ui: &mut Ui, forms: &mut Forms, key: &str, label: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(
            egui::TextEdit::singleline(forms.text.entry(key.into()).or_default())
                .desired_width(450.0),
        );
    });
}
fn multi(ui: &mut Ui, forms: &mut Forms, key: &str, label: &str, rows: usize) {
    ui.label(label);
    ui.add(
        egui::TextEdit::multiline(forms.text.entry(key.into()).or_default())
            .id(egui::Id::new(key))
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    );
}
fn check(ui: &mut Ui, forms: &mut Forms, key: &str, label: &str) {
    ui.checkbox(forms.flags.entry(key.into()).or_default(), label);
}
fn number(
    ui: &mut Ui,
    forms: &mut Forms,
    key: &str,
    label: &str,
    range: std::ops::RangeInclusive<f64>,
    integer: bool,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        let value = forms.numbers.entry(key.into()).or_default();
        if integer {
            let mut number = *value as i64;
            if ui
                .add(
                    egui::DragValue::new(&mut number)
                        .range((*range.start() as i64)..=(*range.end() as i64)),
                )
                .changed()
            {
                *value = number as f64;
            }
        } else {
            ui.add(
                egui::DragValue::new(value)
                    .range(range)
                    .speed(0.1)
                    .max_decimals(2),
            );
        }
    });
}
fn combo(ui: &mut Ui, forms: &mut Forms, key: &str, label: &str, choices: &[(&str, &str)]) {
    let value = forms.text.entry(key.into()).or_default();
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(key)
            .selected_text(
                choices
                    .iter()
                    .find(|(_, v)| *v == value)
                    .map_or(value.as_str(), |(t, _)| *t),
            )
            .show_ui(ui, |ui| {
                for (text, key) in choices {
                    ui.selectable_value(value, (*key).into(), *text);
                }
            });
    });
}
fn path(
    ui: &mut Ui,
    forms: &mut Forms,
    key: &str,
    label: &str,
    kind: &str,
    actions: &mut Vec<Action>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(
            egui::TextEdit::singleline(forms.text.entry(key.into()).or_default())
                .desired_width((ui.available_width() - 95.0).max(180.0)),
        );
        if ui.button("Chọn…").clicked() {
            action(
                actions,
                "browse",
                json!({"key":key,"kind":kind,"title":label}),
            );
        }
    });
}
fn output(ui: &mut Ui, state: &UiState, key: &str) {
    if let Some(value) = state.results.get(key) {
        ui.group(|ui| {
            ui.label(value);
        });
    }
}

pub fn table(
    ui: &mut Ui,
    page: &mut TablePage,
    key: &str,
    columns: &[(&str, &str)],
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        if page.loading {
            ui.spinner();
        }
        ui.label(&page.status);
    });
    egui::ScrollArea::horizontal()
        .id_salt(("table", key))
        .show(ui, |ui| {
            let mut builder = egui_extras::TableBuilder::new(ui)
                .id_salt(("data-table", key))
                .striped(true)
                .resizable(true)
                .max_scroll_height(330.0)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center));
            for _ in columns {
                builder = builder.column(egui_extras::Column::auto().at_least(60.0).clip(true));
            }
            builder
                .header(24.0, |mut header| {
                    for (_, label) in columns {
                        header.col(|ui| {
                            ui.strong(*label);
                        });
                    }
                })
                .body(|body| {
                    body.rows(25.0, page.rows.len(), |mut row| {
                        let index = row.index();
                        let record = &page.rows[index];
                        for (col, (field, _)) in columns.iter().enumerate() {
                            row.col(|ui| {
                                let raw = &record[*field];
                                let text = raw.as_str().map(str::to_owned).unwrap_or_else(|| {
                                    if raw.is_null() {
                                        String::new()
                                    } else {
                                        raw.to_string()
                                    }
                                });
                                if col == 0 {
                                    if ui
                                        .selectable_label(page.selected == Some(index), &text)
                                        .on_hover_text(&text)
                                        .clicked()
                                    {
                                        page.selected = Some(index);
                                    }
                                } else {
                                    ui.label(&text).on_hover_text(&text);
                                }
                            });
                        }
                    });
                });
        });
    if page.rows.is_empty() && !page.loading {
        ui.label("Chưa có dữ liệu");
    }
    ui.horizontal(|ui| {
        if ui
            .add_enabled(page.page > 0 && !page.loading, egui::Button::new("Trước"))
            .clicked()
        {
            action(
                actions,
                "table_page",
                json!({"table":key,"page":page.page-1}),
            );
        }
        ui.label(format!("Trang {}", page.page + 1));
        if ui
            .add_enabled(page.has_next && !page.loading, egui::Button::new("Tiếp"))
            .clicked()
        {
            action(
                actions,
                "table_page",
                json!({"table":key,"page":page.page+1}),
            );
        }
        if ui.button("Làm mới").clicked() {
            action(actions, "table_refresh", json!({"table":key}));
        }
    });
}

pub fn show(ui: &mut Ui, state: &mut UiState, actions: &mut Vec<Action>) {
    match state.page {
        0 => research(ui, state, actions),
        1 => download(ui, state, actions),
        2 => editor(ui, state, actions),
        3 => subtitles(ui, state, actions),
        4 => affiliate(ui, state, actions),
        5 => publish(ui, state, actions),
        6 => settings(ui, state, actions),
        7 => batch(ui, state, actions),
        8 => delivery(ui, state, actions),
        _ => {}
    }
}

fn research(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Thư viện từ khóa Trung Quốc · không cần AI");
    combo(
        ui,
        &mut s.forms,
        "research.niche",
        "Ngách",
        &[
            ("Gia dụng", "Gia dụng"),
            ("Nhà bếp", "Nhà bếp"),
            ("Nhà nhỏ", "Nhà nhỏ"),
            ("Decor", "Decor"),
            ("Vệ sinh", "Vệ sinh"),
            ("Công nghệ", "Công nghệ"),
        ],
    );
    let words = match s.forms.text("research.niche") {
        "Nhà bếp" => "厨房好物 · 厨房神器 · 厨房收纳 · 厨房用品",
        "Nhà nhỏ" => "小户型收纳 · 空间利用 · 折叠家具 · 节省空间",
        "Decor" => "房间装饰 · 桌面布置 · 家居装饰 · 氛围感好物",
        "Vệ sinh" => "清洁神器 · 家务妙招 · 清洁好物 · 浴室收纳",
        "Công nghệ" => "智能家居 · 创意小物 · 数码好物 · 桌面好物",
        _ => "居家好物 · 家居神器 · 生活小妙招 · 实用好物",
    };
    ui.label(words);
    title(ui, "Chấm điểm cơ hội thủ công · 0–100");
    for (key, label) in [
        ("visual", "Hiểu công dụng trong 3 giây"),
        ("engagement", "Tương tác thực"),
        ("product", "Hợp sản phẩm affiliate"),
        ("legibility", "Hình ảnh rõ / ít chữ Trung"),
        ("freshness", "Mức độ mới"),
    ] {
        number(
            ui,
            &mut s.forms,
            &format!("research.{key}"),
            label,
            0.0..=100.0,
            true,
        );
    }
    button(ui, "Tính điểm cơ hội", a, "score");
    output(ui, s, "score");
    egui::CollapsingHeader::new("Lưu nguồn và quyền sử dụng").show(ui, |ui| {
        for (k, l) in [
            ("source.url", "URL / local://"),
            ("source.creator", "Tác giả"),
            ("source.evidence", "Bằng chứng"),
            ("source.platforms", "Nền tảng"),
            ("source.expires", "Hết hạn YYYY-MM-DD"),
        ] {
            field(ui, &mut s.forms, k, l);
        }
        check(
            ui,
            &mut s.forms,
            "source.commercial",
            "Có quyền khai thác thương mại",
        );
        check(ui, &mut s.forms, "source.derivative", "Có quyền chỉnh sửa");
        path(
            ui,
            &mut s.forms,
            "source.evidence_file",
            "Tệp bằng chứng",
            "file",
            a,
        );
        button(ui, "Lưu nguồn", a, "save_source");
    });
    title(ui, "Nguồn đã lưu trong thư viện");
    table(
        ui,
        s.tables.entry("sources".into()).or_default(),
        "sources",
        &[
            ("id", "Mã"),
            ("niche", "Ngách"),
            ("score", "Điểm"),
            ("url", "Nguồn"),
        ],
        a,
    );
}
fn download(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Tải video Douyin có quyền sử dụng");
    multi(
        ui,
        &mut s.forms,
        "download.urls",
        "Dán một hoặc nhiều URL Douyin, mỗi dòng một liên kết",
        4,
    );
    ui.horizontal(|ui| {
        button(ui, "Dán từ clipboard", a, "paste_download");
        button(ui, "Kiểm tra engine", a, "download_health");
    });
    combo(
        ui,
        &mut s.forms,
        "download.mode",
        "Chế độ",
        &[
            ("Tự nhận diện", "auto"),
            ("Danh sách video", "batch"),
            ("Nguyên kênh", "channel"),
        ],
    );
    number(
        ui,
        &mut s.forms,
        "download.max",
        "Số video tối đa (0 = toàn kênh)",
        0.0..=5000.0,
        true,
    );
    path(
        ui,
        &mut s.forms,
        "download.folder",
        "Thư mục tải",
        "folder",
        a,
    );
    for (k, l) in [
        ("download.creator", "Tác giả"),
        ("download.evidence", "Bằng chứng / căn cứ"),
        ("download.platforms", "Nền tảng được phép"),
        ("download.expires", "Ngày hết hạn"),
    ] {
        field(ui, &mut s.forms, k, l);
    }
    path(
        ui,
        &mut s.forms,
        "download.evidence_file",
        "Tệp bằng chứng",
        "file",
        a,
    );
    check(
        ui,
        &mut s.forms,
        "download.commercial",
        "Tôi có quyền khai thác thương mại",
    );
    check(
        ui,
        &mut s.forms,
        "download.derivative",
        "Tôi có quyền chỉnh sửa nội dung",
    );
    ui.horizontal_wrapped(|ui| {
        button(ui, "Bắt đầu tải", a, "download");
        button(ui, "Hủy tải", a, "cancel_download");
        button(ui, "Mở thư mục tải", a, "open_download_folder");
    });
    output(ui, s, "download_health");
    output(ui, s, "download");
    title(ui, "Video đã tải");
    let table_state = s.tables.entry("downloads".into()).or_default();
    table(
        ui,
        table_state,
        "downloads",
        &[
            ("id", "Mã"),
            ("creator", "Tác giả"),
            ("downloaded_file", "Tệp"),
            ("url", "URL"),
        ],
        a,
    );
    button(ui, "Mở video đã chọn trong Studio", a, "import_download");
}

fn editor(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        ui.heading("Studio biên tập video");
        button(ui, "+ Nhập video", a, "import_dialog");
        button(ui, "Xem thử", a, "render_preview");
        button(ui, "Xuất clip", a, "export_one");
    });
    ui.label(&s.editor.status);
    let width = ui.available_width();
    if width < 650.0 {
        editor_left(ui, s, a);
        ui.separator();
        editor_inspector(ui, s, a);
        return;
    }
    let height = (ui.ctx().content_rect().height() - 180.0).max(430.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let split = (width * s.editor.split_ratio).clamp(250.0, (width - 250.0).max(250.0));
    let divider =
        egui::Rect::from_min_size(rect.min + egui::vec2(split, 0.0), egui::vec2(7.0, height));
    let response = ui
        .interact(
            divider,
            egui::Id::new("studio-horizontal-split"),
            egui::Sense::drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if response.dragged() {
        s.editor.split_ratio = ((split + response.drag_delta().x) / width).clamp(0.3, 0.72);
    }
    ui.painter().rect_filled(
        divider.shrink2(egui::vec2(2.5, 0.0)),
        2.0,
        ui.visuals().widgets.noninteractive.bg_stroke.color,
    );
    let left_rect =
        egui::Rect::from_min_max(rect.min, egui::pos2(divider.left() - 4.0, rect.bottom()));
    let right_rect =
        egui::Rect::from_min_max(egui::pos2(divider.right() + 4.0, rect.top()), rect.max);
    let mut left = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("studio-left")
            .max_rect(left_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    editor_left(&mut left, s, a);
    let mut right = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("studio-right")
            .max_rect(right_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("studio-inspector-scroll")
        .max_height(height)
        .show(&mut right, |right| editor_inspector(right, s, a));
    ui.expand_to_include_rect(left.min_rect());
    ui.expand_to_include_rect(right.min_rect());
}
fn editor_left(left: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    left.strong(format!("Thư viện video · {} clip", s.editor.clips.len()));
    egui::Resize::default()
        .id_salt("studio-library-resize")
        .default_height(if s.editor.clips.len() > 5 {
            150.0
        } else {
            110.0
        })
        .min_height(80.0)
        .max_height(330.0)
        .resizable([false, true])
        .show(left, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("clip-library")
                .max_height(ui.available_height().min(330.0))
                .min_scrolled_height(80.0)
                .show(ui, |ui| {
                    for (index, clip) in s.editor.clips.iter().enumerate() {
                        if ui
                            .selectable_label(
                                s.editor.selected == Some(index),
                                clip.path.file_name().unwrap_or_default().to_string_lossy(),
                            )
                            .clicked()
                        {
                            action(a, "select_clip", json!(index));
                        }
                    }
                });
        });
    left.horizontal_wrapped(|ui| {
        button(ui, "Bỏ clip", a, "remove_clip");
        button(ui, "Xóa", a, "clear_clips");
        button(ui, "Lưu project", a, "save_project_dialog");
        button(ui, "Mở project", a, "open_project_dialog");
    });
    if s.editor.masks_visible {
        mask_canvas(left, s, a);
    } else if let Some(texture) = &s.video_texture {
        left.add(egui::Image::new(texture).max_size(egui::vec2(
            left.available_width(),
            (left.ctx().content_rect().height() - 510.0).max(110.0),
        )));
    } else {
        left.allocate_ui(egui::vec2(left.available_width(), 180.0), |ui| {
            ui.centered_and_justified(|ui| {
                ui.label("Nhập clip để phát video và âm thanh");
            });
        });
    }
    left.horizontal_wrapped(|ui| {
        button(
            ui,
            if s.playback_playing {
                "Tạm dừng"
            } else {
                "Phát"
            },
            a,
            "play_pause",
        );
        button(ui, "Clip gốc", a, "original");
        left_time(ui, s.playback_position, s.playback_duration);
    });
    if !s.seek_dragging {
        s.seek = s.playback_position;
    }
    let seek = left.add(egui::Slider::new(&mut s.seek, 0.0..=s.playback_duration).text("Vị trí"));
    if seek.drag_started() {
        s.seek_dragging = true;
    }
    if seek.drag_stopped() || (seek.changed() && !seek.dragged()) {
        s.seek_dragging = false;
        action(a, "seek", json!(s.seek));
    }
    let volume = left.add(egui::Slider::new(&mut s.volume, 0.0..=1.0).text("Âm lượng"));
    if volume.changed() {
        action(a, "volume", json!(s.volume));
    }
    left.horizontal_wrapped(|ui| {
        button(ui, "⌞ Điểm vào", a, "mark_in");
        button(ui, "⌝ Điểm ra", a, "mark_out");
        button(ui, "Vùng che", a, "mask_frame");
    });
}
fn editor_inspector(right: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    right.horizontal_wrapped(|ui| {
        for (index, label) in ["Khung", "Che", "Chữ/âm", "Xuất"].into_iter().enumerate() {
            ui.selectable_value(&mut s.editor.inspector, index, label);
        }
    });
    let inspector = s.editor.inspector;
    if inspector == 3 {
        right.label("THƯ MỤC ĐÍCH");
        right.text_edit_singleline(&mut s.editor.output);
        if right.button("Chọn thư mục…").clicked() {
            action(a, "browse", json!({"key":"editor.output","kind":"folder"}));
        }
        right.checkbox(
            &mut s.editor.rights,
            "Tôi có quyền biên tập và sử dụng những clip này",
        );
        right.label("Bản xuất H.264/AAC; giữ nguyên file gốc và thiết lập riêng từng clip.");
        button(right, "Xuất toàn bộ clip", a, "export_all");
        button(right, "Mở MP4 đã xuất", a, "open_export");
        return;
    }
    let Some(clip) = s.editor.selected_clip_mut() else {
        right.label("Chọn clip để chỉnh sửa");
        return;
    };
    let before = clip.edit.clone();
    match inspector {
        0 => {
            let old_geometry = (clip.edit.output_size, clip.edit.fit_mode.clone());
            egui::ComboBox::from_id_salt("output-format")
                .selected_text(format!(
                    "{}×{}",
                    clip.edit.output_size[0], clip.edit.output_size[1]
                ))
                .show_ui(right, |ui| {
                    for (label, size) in FORMATS {
                        ui.selectable_value(&mut clip.edit.output_size, size, label);
                    }
                });
            egui::ComboBox::from_id_salt("fit")
                .selected_text(match clip.edit.fit_mode.as_str() {
                    "crop" => "Cắt vừa khung",
                    "pad" => "Giữ toàn cảnh / viền đen",
                    "blur" => "Nền mờ",
                    value => value,
                })
                .show_ui(right, |ui| {
                    for (label, key) in [
                        ("Cắt vừa khung", "crop"),
                        ("Giữ toàn cảnh / viền đen", "pad"),
                        ("Nền mờ", "blur"),
                    ] {
                        ui.selectable_value(&mut clip.edit.fit_mode, key.into(), label);
                    }
                });
            right.add(egui::Slider::new(&mut clip.edit.brightness, -0.5..=0.5).text("Độ sáng"));
            right.add(egui::Slider::new(&mut clip.edit.contrast, 0.5..=2.0).text("Tương phản"));
            right.add(egui::Slider::new(&mut clip.edit.saturation, 0.0..=2.0).text("Bão hòa"));
            right.label("Cắt từ (giây)");
            right.add(
                egui::DragValue::new(&mut clip.edit.trim_start)
                    .range(0.0..=36000.0)
                    .speed(0.25),
            );
            right.label("Cắt đến (0 = đến hết)");
            right.add(
                egui::DragValue::new(&mut clip.edit.trim_end)
                    .range(0.0..=36000.0)
                    .speed(0.25),
            );
            if right.button("Đặt lại màu / cắt").clicked() {
                clip.edit.brightness = 0.0;
                clip.edit.contrast = 1.0;
                clip.edit.saturation = 1.0;
                clip.edit.trim_start = 0.0;
                clip.edit.trim_end = 0.0;
            }
            if old_geometry != (clip.edit.output_size, clip.edit.fit_mode.clone()) {
                clip.edit.masks.clear();
                clip.raw_mask_values = None;
                action(a, "invalidate_frame", Value::Null);
            }
        }
        1 => {
            right.label(
                "Tạm dừng và kéo chuột trên khung hình để chọn vùng che. Chuột phải hoàn tác.",
            );
            egui::ComboBox::from_id_salt("mask-mode")
                .selected_text(if clip.edit.mask_mode == "solid" {
                    "Che kín"
                } else {
                    "Làm mờ vùng chọn"
                })
                .show_ui(right, |ui| {
                    ui.selectable_value(&mut clip.edit.mask_mode, "blur".into(), "Làm mờ");
                    ui.selectable_value(&mut clip.edit.mask_mode, "solid".into(), "Che kín");
                });
            button(right, "Khoanh vùng tại khung đang xem", a, "mask_frame");
            button(right, "Tự nhận diện chữ Trung tại khung này", a, "ocr");
            if right.button("Xóa tất cả vùng che").clicked() {
                clip.edit.masks.clear();
                clip.raw_mask_values = None;
            }
            button(right, "Quay về trình phát", a, "return_playback");
            right.label(format!("{} / 12 vùng che", clip.edit.masks.len()));
        }
        2 => {
            right.label("CTA trên video");
            if right.text_edit_singleline(&mut clip.edit.cta).changed() {
                action(a, "cta_changed", Value::Null);
            }
            right.label(&s.cta_feedback);
            if let Some(texture) = &s.cta_texture {
                right.add(egui::Image::new(texture).max_width(right.available_width()));
            }
            right.label("Nguồn");
            right.text_edit_singleline(&mut clip.edit.source_url);
            right.label("Phụ đề SRT");
            if right
                .text_edit_singleline(&mut clip.edit.subtitle)
                .changed()
            {
                clip.edit.subtitle_asset = None;
                action(
                    a,
                    "invalidate_asset",
                    json!({"id":clip.id,"kind":"subtitle"}),
                );
            }
            if right.button("Chọn SRT…").clicked() {
                action(
                    a,
                    "browse",
                    json!({"key":"editor.subtitle","kind":"file","clip_id":clip.id}),
                );
            }
            right.label("Thuyết minh");
            if right.text_edit_singleline(&mut clip.edit.voice).changed() {
                clip.edit.voice_asset = None;
                action(a, "invalidate_asset", json!({"id":clip.id,"kind":"voice"}));
            }
            if right.button("Chọn audio…").clicked() {
                action(
                    a,
                    "browse",
                    json!({"key":"editor.voice","kind":"file","clip_id":clip.id}),
                );
            }
        }
        _ => {}
    }
    if before != clip.edit {
        clip.revision += 1;
    }
}

fn left_time(ui: &mut Ui, p: f64, d: f64) {
    ui.label(format!(
        "{:02}:{:02} / {:02}:{:02}",
        (p as u64) / 60,
        (p as u64) % 60,
        (d as u64) / 60,
        (d as u64) % 60
    ));
}
fn mask_canvas(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    let Some(texture) = &s.mask_texture else {
        ui.label("Đang tải khung vùng che");
        return;
    };
    let size = texture.size_vec2();
    let scale = (ui.available_width() / size.x)
        .min((ui.ctx().content_rect().height() - 520.0).clamp(110.0, 330.0) / size.y);
    let response = ui.add(
        egui::Image::new(texture)
            .fit_to_exact_size(size * scale)
            .sense(egui::Sense::click_and_drag()),
    );
    let rect = response.rect;
    let point = |p: egui::Pos2| {
        [
            ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
            ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0),
        ]
    };
    if response.drag_started() {
        s.editor.drag_start = response.interact_pointer_pos().map(point);
    }
    if response.secondary_clicked()
        && let Some(clip) = s.editor.selected_clip_mut()
    {
        clip.edit.masks.pop();
        clip.revision += 1;
    }
    if response.drag_stopped()
        && let Some(start) = s.editor.drag_start.take()
        && let Some(end) = response.interact_pointer_pos().map(point)
    {
        action(
            a,
            "add_mask",
            json!([
                start[0].min(end[0]),
                start[1].min(end[1]),
                (end[0] - start[0]).abs(),
                (end[1] - start[1]).abs()
            ]),
        );
    }
    if let Some(clip) = s.editor.selected_clip() {
        for region in &clip.edit.masks {
            let r = egui::Rect::from_min_size(
                rect.min
                    + egui::vec2(
                        region.x as f32 * rect.width(),
                        region.y as f32 * rect.height(),
                    ),
                egui::vec2(
                    region.width as f32 * rect.width(),
                    region.height as f32 * rect.height(),
                ),
            );
            ui.painter()
                .rect_stroke(r, 0.0, (2.0, Color32::RED), egui::StrokeKind::Inside);
        }
    }
}

fn subtitles(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Nhận dạng Trung → SRT · offline");
    path(ui, &mut s.forms, "subtitle.file", "Video", "file", a);
    combo(
        ui,
        &mut s.forms,
        "subtitle.model",
        "Model",
        &[
            ("tiny", "tiny"),
            ("base", "base"),
            ("small", "small"),
            ("medium", "medium"),
        ],
    );
    path(
        ui,
        &mut s.forms,
        "subtitle.model_dir",
        "Thư mục model CTranslate2",
        "folder",
        a,
    );
    path(
        ui,
        &mut s.forms,
        "subtitle.vad",
        "Silero VAD (để trống dùng bản đi kèm)",
        "file",
        a,
    );
    button(ui, "TẠO PHỤ ĐỀ TRUNG (.srt)", a, "transcribe");
    button(ui, "Hủy nhận dạng", a, "cancel_asr");
    title(ui, "Gemini Free API · Dịch Trung → Việt");
    path(ui, &mut s.forms, "translate.src", "SRT nguồn", "file", a);
    path(ui, &mut s.forms, "translate.dest", "SRT đích", "save", a);
    field(ui, &mut s.forms, "translate.model", "Model Free Tier");
    check(
        ui,
        &mut s.forms,
        "translate.free",
        "Tôi xác nhận Gemini project ở Free Tier và hiểu hạn mức",
    );
    let old = s.forms.text("translate.niche").to_owned();
    combo(
        ui,
        &mut s.forms,
        "translate.niche",
        "Ngách",
        &[
            ("Gia dụng", "Gia dụng"),
            ("Nhà bếp", "Nhà bếp"),
            ("Mỹ phẩm", "Mỹ phẩm"),
        ],
    );
    if old != s.forms.text("translate.niche") {
        action(a, "glossary_load", Value::Null);
    }
    multi(
        ui,
        &mut s.forms,
        "glossary",
        "Glossary JSON Trung → Việt",
        4,
    );
    button(ui, "Lưu glossary ngách", a, "glossary_save");
    multi(ui, &mut s.forms, "translate.context", "Ngữ cảnh", 2);
    check(
        ui,
        &mut s.forms,
        "translate.review",
        "Hậu kiểm bằng lượt Gemini thứ hai (thêm quota)",
    );
    ui.horizontal_wrapped(|ui| {
        button(ui, "DỊCH BẰNG GEMINI", a, "translate");
        button(ui, "Xem SRT / kiểm tra chất lượng", a, "srt_qc");
    });
    output(ui, s, "srt_qc");
    title(ui, "Lồng tiếng Việt · SAPI hoặc Piper local");
    combo(
        ui,
        &mut s.forms,
        "voice.engine",
        "Engine",
        &[
            ("Giọng hệ thống SAPI", "system"),
            ("Piper offline", "piper"),
        ],
    );
    field(ui, &mut s.forms, "voice.id", "Voice ID");
    button(ui, "Liệt kê giọng hệ thống", a, "voices");
    output(ui, s, "voices");
    path(
        ui,
        &mut s.forms,
        "voice.piper",
        "Piper executable",
        "file",
        a,
    );
    path(
        ui,
        &mut s.forms,
        "voice.model",
        "Model giọng Piper",
        "file",
        a,
    );
    multi(ui, &mut s.forms, "voice.text", "Lời thoại tiếng Việt", 3);
    path(ui, &mut s.forms, "voice.dest", "WAV đích", "save", a);
    button(ui, "TẠO GIỌNG ĐỌC VIỆT", a, "voice");
}

fn affiliate(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Sản phẩm / chiến dịch affiliate");
    for (k, l) in [
        ("product.name", "Sản phẩm"),
        ("product.niche", "Ngách"),
        ("product.url", "Link affiliate HTTPS"),
        ("product.campaign", "Chiến dịch"),
    ] {
        field(ui, &mut s.forms, k, l);
    }
    button(ui, "Lưu sản phẩm", a, "save_product");
    table(
        ui,
        s.tables.entry("products".into()).or_default(),
        "products",
        &[
            ("id", "Mã"),
            ("name", "Sản phẩm"),
            ("niche", "Ngách"),
            ("affiliate_url", "Link"),
            ("campaign", "Chiến dịch"),
        ],
        a,
    );
    title(ui, "Tính CTR · chuyển đổi · RPM");
    for (k, l) in [
        ("views", "Lượt xem"),
        ("clicks", "Click"),
        ("orders", "Đơn"),
        ("commission", "Hoa hồng"),
        ("product", "Mã sản phẩm (0 = chỉ tính)"),
    ] {
        number(
            ui,
            &mut s.forms,
            &format!("metrics.{k}"),
            l,
            0.0..=999_999_999.0,
            k != "commission",
        );
    }
    button(ui, "Tính và lưu kết quả", a, "metrics");
    output(ui, s, "metrics");
    title(ui, "Báo cáo affiliate CSV");
    let old = s.forms.text("report.path").to_owned();
    path(ui, &mut s.forms, "report.path", "CSV", "file", a);
    if old != s.forms.text("report.path") {
        action(a, "report_path_changed", Value::Null);
    }
    button(ui, "TỔNG HỢP VIDEO → CLICK → ĐƠN → HOA HỒNG", a, "report");
    ui.label(&s.report_source);
    ui.label(&s.report_status);
    output(ui, s, "report");
    table(
        ui,
        s.tables.entry("report".into()).or_default(),
        "report",
        &[
            ("campaign", "Chiến dịch"),
            ("video_id", "Video"),
            ("platform", "Nền tảng"),
            ("views", "Lượt xem"),
            ("clicks", "Click"),
            ("orders", "Đơn"),
            ("commission", "Hoa hồng"),
        ],
        a,
    );
}

fn publish(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Lên lịch qua Postiz");
    ui.label(
        "Chỉ sử dụng kênh đã OAuth và được Postiz hỗ trợ. Upload lên cloud trước khi tắt máy.",
    );
    path(ui, &mut s.forms, "publish.file", "MP4 xuất bản", "file", a);
    let parsed = chrono::DateTime::parse_from_rfc3339(s.forms.text("publish.when")).ok();
    let mut date = parsed.as_ref().map_or_else(
        || (chrono::Local::now() + chrono::Duration::days(1)).date_naive(),
        |d| d.date_naive(),
    );
    let mut hour = parsed.as_ref().map_or(9, |d| d.hour());
    let mut minute = parsed.as_ref().map_or(0, |d| d.minute());
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Ngày / giờ máy");
        changed |= ui
            .add(egui_extras::DatePickerButton::new(&mut date).id_salt("schedule-date"))
            .changed();
        changed |= ui
            .add(egui::DragValue::new(&mut hour).range(0..=23).suffix(" giờ"))
            .changed();
        changed |= ui
            .add(
                egui::DragValue::new(&mut minute)
                    .range(0..=59)
                    .suffix(" phút"),
            )
            .changed();
        ui.label(chrono::Local::now().format("%Z %:z").to_string());
    });
    if changed && let Some(naive) = date.and_hms_opt(hour, minute, 0) {
        if let Some(value) = chrono::Local.from_local_datetime(&naive).single() {
            s.forms
                .text
                .insert("publish.when".into(), value.to_rfc3339());
        } else {
            s.alert=Some("Thời điểm này không xác định duy nhất trong múi giờ máy. Chọn giờ khác hoặc nhập ISO 8601 kèm offset.".into());
        }
    }
    field(
        ui,
        &mut s.forms,
        "publish.when",
        "Ngày/giờ ISO 8601 kèm múi giờ",
    );
    multi(
        ui,
        &mut s.forms,
        "publish.caption",
        "Nội dung / nguồn / công khai affiliate",
        4,
    );
    ui.add_enabled_ui(!s.channels_busy, |ui| {
        ui.horizontal_wrapped(|ui| {
            button(ui, "Xem kênh đã kết nối", a, "channels");
            if ui.button("Nạp lại cấu hình từ Postiz").clicked() {
                action(a, "channels", json!({"refresh":true}));
            }
        });
    });
    for (index, channel) in s.channels.iter_mut().enumerate() {
        channel_form(ui, index, channel);
    }
    egui::CollapsingHeader::new("Cấu hình JSON nâng cao đã xác minh").show(ui, |ui| {
        check(
            ui,
            &mut s.forms,
            "publish.advanced",
            "Dùng cấu hình JSON nâng cao",
        );
        multi(
            ui,
            &mut s.forms,
            "publish.targets",
            "Danh sách integration/settings JSON",
            4,
        );
    });
    check(
        ui,
        &mut s.forms,
        "publish.review",
        "Tôi đã rà soát quyền đăng, nguồn, link affiliate và thông số từng kênh",
    );
    ui.add_enabled_ui(!s.publication_busy, |ui| {
        button(ui, "Xem lại và lên lịch", a, "prepare_publish")
    });
    output(ui, s, "publish");
    title(ui, "Receipt và đối soát");
    combo(
        ui,
        &mut s.forms,
        "receipts.status",
        "Trạng thái",
        &[
            ("Tất cả", ""),
            ("Cần đối soát", "unresolved"),
            ("Chưa xác định", "unknown"),
            ("Đang gửi", "sending"),
            ("API đã nhận", "accepted"),
            ("Bị từ chối", "rejected"),
            ("Chưa tạo bài", "not_sent"),
        ],
    );
    field(ui, &mut s.forms, "receipts.search", "Mã submission");
    table(
        ui,
        s.tables.entry("receipts".into()).or_default(),
        "receipts",
        &[
            ("id", "Submission"),
            ("status", "Trạng thái"),
            ("provider_ids", "Post ID"),
            ("scheduled_at", "Lịch"),
            ("updated_at", "Cập nhật"),
            ("error", "Chi tiết"),
        ],
        a,
    );
    ui.horizontal_wrapped(|ui| {
        button(ui, "Đối soát lượt gửi", a, "reconcile");
        button(ui, "Xác nhận chưa tạo bài", a, "confirm_not_sent");
    });
    output(ui, s, "reconcile");
}
fn channel_form(ui: &mut Ui, index: usize, c: &mut ChannelForm) {
    let name = c.channel["name"]
        .as_str()
        .or_else(|| c.channel["identifier"].as_str())
        .unwrap_or("Kênh");
    egui::CollapsingHeader::new(format!("{name} · {}", c.channel["id"]))
        .id_salt(("channel", index))
        .default_open(true)
        .show(ui, |ui| {
            ui.checkbox(&mut c.selected, "Chọn kênh này");
            if !c.error.is_empty() {
                ui.colored_label(Color32::YELLOW, &c.error);
            }
            for field in &c.fields {
                ui.push_id(&field.name, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let enabled = field.required || c.enabled.contains(&field.name);
                        if !field.required {
                            let mut active = enabled;
                            if ui.checkbox(&mut active, "").changed() {
                                if active {
                                    c.enabled.insert(field.name.clone());
                                } else {
                                    c.enabled.remove(&field.name);
                                }
                            }
                        }
                        ui.label(RichText::new(&field.label).strong());
                        ui.add_enabled_ui(enabled, |ui| {
                            let value = c
                                .values
                                .entry(field.name.clone())
                                .or_insert_with(|| field.initial.clone());
                            match field.kind {
                                FieldKind::Boolean => {
                                    let mut b = value.as_bool().unwrap_or(false);
                                    if ui.checkbox(&mut b, "").changed() {
                                        *value = json!(b);
                                    }
                                }
                                FieldKind::Integer => {
                                    let mut n = value.as_i64().unwrap_or(0);
                                    if ui.add(egui::DragValue::new(&mut n)).changed() {
                                        *value = json!(n);
                                    }
                                }
                                FieldKind::Number => {
                                    let mut n = value.as_f64().unwrap_or(0.0);
                                    if ui.add(egui::DragValue::new(&mut n)).changed() {
                                        *value = json!(n);
                                    }
                                }
                                FieldKind::Enum => {
                                    egui::ComboBox::from_id_salt("enum")
                                        .selected_text(value.to_string())
                                        .show_ui(ui, |ui| {
                                            if let Some(values) =
                                                field.definition["enum"].as_array()
                                            {
                                                for choice in values {
                                                    if ui
                                                        .selectable_label(
                                                            value == choice,
                                                            choice.to_string(),
                                                        )
                                                        .clicked()
                                                    {
                                                        *value = choice.clone();
                                                    }
                                                }
                                            }
                                        });
                                }
                                _ => {
                                    let mut text = value
                                        .as_str()
                                        .map(str::to_owned)
                                        .unwrap_or_else(|| value.to_string());
                                    if ui.text_edit_singleline(&mut text).changed() {
                                        *value = json!(text);
                                    }
                                }
                            }
                            match douyin_integrations::channels::normalize_control_value(
                                field, value,
                            ) {
                                Ok(normalized) => *value = normalized,
                                Err(error) => {
                                    ui.colored_label(Color32::RED, error.to_string());
                                }
                            }
                        });
                    });
                });
            }
        });
}

fn settings(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Cài đặt ứng dụng và khóa API");
    check(ui, &mut s.forms, "appearance.light", "Giao diện sáng");
    number(
        ui,
        &mut s.forms,
        "cpu.threads",
        "Luồng xử lý CPU",
        1.0..=128.0,
        true,
    );
    field(ui, &mut s.forms, "postiz.url", "Postiz API URL");
    button(ui, "Lưu tùy chọn", a, "preferences");
    for (field, label, name) in [
        (
            "secret.gemini",
            "Gemini API key",
            crate::operations::GEMINI_SECRET,
        ),
        (
            "secret.postiz",
            "Postiz API key",
            crate::operations::POSTIZ_SECRET,
        ),
    ] {
        ui.label(label);
        ui.add(
            egui::TextEdit::singleline(s.forms.text.entry(field.into()).or_default())
                .password(true)
                .desired_width(450.0),
        );
        ui.horizontal(|ui| {
            if ui.button("Lưu vào kho khóa hệ điều hành").clicked() {
                action(a, "save_secret", json!({"name":name,"field":field}));
            }
            if ui.button("Xóa khóa").clicked() {
                action(a, "delete_secret", json!({"name":name}));
            }
        });
    }
    button(ui, "Nạp khóa từ kho hệ điều hành", a, "load_secrets");
    title(ui, "Engine và model offline");
    path(
        ui,
        &mut s.forms,
        "models.folder",
        "Model OCR (để trống dùng bản đi kèm)",
        "folder",
        a,
    );
    ui.horizontal_wrapped(|ui| {
        button(ui, "Kiểm tra FFmpeg / FFprobe", a, "ffmpeg_check");
        button(ui, "Kiểm tra OCR offline", a, "ocr_check");
        button(ui, "Chẩn đoán downloader", a, "download_health");
        button(ui, "Cập nhật yt-dlp chính thức", a, "download_update");
    });
    output(ui, s, "ffmpeg_check");
    output(ui, s, "ocr_check");
    output(ui, s, "download_health");
    output(ui, s, "download_update");
    title(ui, "Quyền riêng tư và nhật ký");
    button(
        ui,
        "Xóa metadata cá nhân trong thư viện",
        a,
        "confirm_scrub",
    );
    path(
        ui,
        &mut s.forms,
        "logs.dest",
        "Xuất log đã che bí mật",
        "save",
        a,
    );
    button(ui, "Xuất nhật ký", a, "export_logs");
}
fn batch(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Manifest video local");
    path(
        ui,
        &mut s.forms,
        "batch.source",
        "Thư mục video",
        "folder",
        a,
    );
    path(
        ui,
        &mut s.forms,
        "batch.manifest",
        "Manifest CSV / JSON",
        "save",
        a,
    );
    field(
        ui,
        &mut s.forms,
        "batch.expires",
        "Giấy phép hết hạn YYYY-MM-DD",
    );
    check(
        ui,
        &mut s.forms,
        "batch.rights",
        "Tôi có quyền chỉnh sửa và sử dụng các video",
    );
    button(ui, "Tạo manifest local", a, "local_manifest");
    button(ui, "Nhập manifest vào hàng đợi", a, "enqueue");
    path(
        ui,
        &mut s.forms,
        "batch.output",
        "Thư mục xuất",
        "folder",
        a,
    );
    ui.horizontal_wrapped(|ui| {
        button(ui, "Chạy hàng đợi", a, "start_queue");
        button(ui, "Hủy batch", a, "cancel_queue");
        button(ui, "Thử lại job lỗi", a, "retry_failed");
        button(ui, "Khôi phục job gián đoạn", a, "recover_queue");
    });
    ui.label(&s.queue_summary);
    combo(
        ui,
        &mut s.forms,
        "batch.status",
        "Lọc trạng thái",
        &[
            ("Tất cả", ""),
            ("Đang chờ", "pending"),
            ("Đang chạy", "running"),
            ("Hoàn tất", "done"),
            ("Lỗi", "failed"),
        ],
    );
    table(
        ui,
        s.tables.entry("queue".into()).or_default(),
        "queue",
        &[
            ("id", "Job"),
            ("source_file", "Clip"),
            ("status", "Trạng thái"),
            ("attempts", "Lượt thử"),
            ("result_path", "Kết quả"),
            ("error", "Chi tiết"),
        ],
        a,
    );
    button(ui, "Thử lại job được chọn", a, "retry_selected");
}
fn delivery(ui: &mut Ui, s: &mut UiState, a: &mut Vec<Action>) {
    title(ui, "Kiểm tra kỹ thuật video trước khi lên lịch");
    path(ui, &mut s.forms, "delivery.file", "Video", "file", a);
    combo(
        ui,
        &mut s.forms,
        "delivery.platform",
        "Nền tảng",
        &[
            ("YouTube Shorts", "youtube"),
            ("Facebook Reels", "facebook"),
            ("TikTok", "tiktok"),
            ("Instagram Reels", "instagram"),
            ("Threads", "threads"),
        ],
    );
    multi(ui, &mut s.forms, "delivery.credit", "Mô tả / nguồn", 3);
    button(ui, "KIỂM TRA VIDEO / CTA / NGUỒN", a, "preflight");
    output(ui, s, "preflight");
}
