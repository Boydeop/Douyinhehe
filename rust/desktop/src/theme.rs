use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle};

pub fn apply(ctx: &egui::Context, light: bool) {
    let mut visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    let color = |r, g, b| Color32::from_rgb(r, g, b);
    let (text, canvas, surface, field, border, selection, accent) = if light {
        (
            color(23, 34, 56),
            color(242, 245, 250),
            Color32::WHITE,
            Color32::WHITE,
            color(178, 191, 209),
            color(248, 230, 223),
            color(175, 79, 48),
        )
    } else {
        (
            color(234, 240, 250),
            color(12, 22, 37),
            color(21, 33, 54),
            color(13, 22, 40),
            color(55, 76, 101),
            color(23, 76, 76),
            color(69, 212, 190),
        )
    };
    visuals.override_text_color = Some(text);
    visuals.panel_fill = canvas;
    visuals.window_fill = surface;
    visuals.extreme_bg_color = field;
    visuals.faint_bg_color = surface;
    visuals.selection.bg_fill = selection;
    visuals.selection.stroke = Stroke::new(1.0_f32, accent);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border);
    visuals.widgets.inactive.bg_fill = surface;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border);
    visuals.widgets.hovered.bg_fill = selection;
    visuals.widgets.active.bg_fill = selection;
    visuals.hyperlink_color = accent;
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.slider_width = 150.0;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(15.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(15.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(22.0, FontFamily::Proportional),
        );
    });
}
