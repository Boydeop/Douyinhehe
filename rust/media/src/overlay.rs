//! Full-text CTA measurement using the same FreeType fonts/anchor convention as Pillow.
use crate::{MediaError, Result};
use freetype::{
    Face, Library,
    face::{KerningMode, LoadFlag},
};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
use unicode_normalization::char::canonical_combining_class;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub bounds: (i32, i32, i32, i32),
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CTALayout {
    pub font_size: u32,
    pub lines: Vec<TextLine>,
    pub background: Option<(i32, i32, i32, i32)>,
    pub reduced: bool,
}
struct FontSystem {
    path: PathBuf,
    data: Arc<Vec<u8>>,
    library: Library,
    faces: HashMap<u32, Face>,
}
thread_local! {static FONT:RefCell<Option<FontSystem>>=const {RefCell::new(None)};}
#[cfg(feature = "benchmark-support")]
thread_local! {static FONT_LOADS:std::cell::Cell<u64>=const {std::cell::Cell::new(0)};}
/// Clear the calling thread's loaded faces as original cached_font.cache_clear does.
/// The independently memoized default font path is retained.
#[cfg(feature = "benchmark-support")]
pub fn benchmark_cache_clear_fonts() {
    FONT.with(|font| *font.borrow_mut() = None);
    FONT_LOADS.with(|loads| loads.set(0));
}
/// Successful per-size FreeType face creations on the calling benchmark thread.
/// The default-path probe is excluded, matching cached_font.cache_info().misses.
#[cfg(feature = "benchmark-support")]
pub fn benchmark_font_loads() -> u64 {
    FONT_LOADS.with(std::cell::Cell::get)
}

fn font_error(error: impl std::fmt::Display) -> MediaError {
    MediaError::runtime(format!("Không nạp được font CTA: {error}"))
}
pub(crate) fn bundled_cjk_font() -> Option<PathBuf> {
    let app = std::env::current_exe().ok()?;
    let file = app.parent()?.join("fonts/NotoSansCJKsc-Bold.otf");
    file.is_file().then_some(file)
}
// Matches original font_path(maxsize=1); explicit overrides are checked separately.
fn default_font() -> Result<PathBuf> {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    if let Some(path) = PATH.get() {
        return Ok(path.clone());
    }
    let path = find_default_font()?;
    Ok(PATH.get_or_init(|| path).clone())
}
fn selected_font() -> Result<PathBuf> {
    std::env::var_os("DOUYINHEHE_FONT")
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(default_font)
}
fn find_default_font() -> Result<PathBuf> {
    let options = [
        "C:/Windows/Fonts/arialbd.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "C:/Windows/Fonts/msyh.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "DejaVuSans.ttf",
    ];
    let mut options = options.map(PathBuf::from).to_vec();
    options.extend(bundled_cjk_font());
    first_loadable_font(&options)?.ok_or_else(|| {
        MediaError::runtime(
            "Không tìm thấy font chữ để xuất CTA; hãy cài font hoặc cấu hình DOUYINHEHE_FONT.",
        )
    })
}
fn first_loadable_font(options: &[PathBuf]) -> Result<Option<PathBuf>> {
    let library = Library::init().map_err(font_error)?;
    Ok(options
        .iter()
        .find(|path| {
            library
                .new_face(path.as_path(), 0)
                .and_then(|face| face.set_pixel_sizes(0, 18))
                .is_ok()
        })
        .cloned())
}
fn with_face<T>(size: u32, action: impl FnOnce(&Face, &[u8]) -> Result<T>) -> Result<T> {
    with_face_for(size, None, action)
}
fn with_face_for<T>(
    size: u32,
    selected: Option<&Path>,
    action: impl FnOnce(&Face, &[u8]) -> Result<T>,
) -> Result<T> {
    FONT.with(|store| {
        let mut store = store.borrow_mut();
        let path = if let Some(path) = selected {
            path.to_owned()
        } else {
            selected_font()?
        };
        if store.as_ref().is_none_or(|s| s.path != path) {
            let data = Arc::new(std::fs::read(&path)?);
            let library = Library::init().map_err(font_error)?;
            *store = Some(FontSystem {
                path,
                data,
                library,
                faces: HashMap::new(),
            });
        }
        let Some(font) = store.as_mut() else {
            return Err(font_error("font cache unavailable"));
        };
        if !font.faces.contains_key(&size) {
            let face = font.library.new_face(&font.path, 0).map_err(font_error)?;
            face.set_pixel_sizes(0, size).map_err(font_error)?;
            font.faces.insert(size, face);
            #[cfg(feature = "benchmark-support")]
            FONT_LOADS.with(|loads| loads.set(loads.get().saturating_add(1)));
        }
        let Some(face) = font.faces.get(&size) else {
            return Err(font_error("font face unavailable"));
        };
        action(face, &font.data)
    })
}
#[derive(Clone, Copy)]
struct GlyphPosition {
    glyph: u32,
    x: i64,
    y: i64,
    advance: i64,
}

// The original Windows distribution uses Pillow's BASIC layout when FriBidi
// is absent. Its hinted advances participate in wrapping as well as drawing.
fn windows_cta_glyphs(text: &str, face: &Face) -> Result<Vec<GlyphPosition>> {
    let mut glyphs: Vec<GlyphPosition> = Vec::new();
    let has_kerning = face.has_kerning();
    for character in text.chars() {
        let glyph = face.get_char_index(character as usize).unwrap_or(0);
        face.load_glyph(glyph, LoadFlag::DEFAULT)
            .map_err(font_error)?;
        if has_kerning
            && glyph != 0
            && let Some(previous) = glyphs.last_mut().filter(|p| p.glyph != 0)
            && let Ok(delta) = face.get_kerning(previous.glyph, glyph, KerningMode::KerningDefault)
        {
            // Pillow adds the rounded kerning value directly to the 26.6 advance.
            previous.advance += i64::from(pixel(delta.x));
        }
        glyphs.push(GlyphPosition {
            glyph,
            x: 0,
            y: 0,
            advance: face.glyph().metrics().horiAdvance.into(),
        });
    }
    Ok(glyphs)
}

fn cta_glyphs(text: &str, size: u32, face: &Face, data: &[u8]) -> Result<Vec<GlyphPosition>> {
    if cfg!(windows) {
        windows_cta_glyphs(text, face)
    } else {
        glyphs(text, size, data)
    }
}

fn glyphs(text: &str, size: u32, data: &[u8]) -> Result<Vec<GlyphPosition>> {
    let face =
        rustybuzz::Face::from_slice(data, 0).ok_or_else(|| font_error("font table invalid"))?;
    let units = f64::from(face.units_per_em());
    let scale = f64::from(size) * 64.0 / units;
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let output = rustybuzz::shape(&face, &[], buffer);
    Ok(output
        .glyph_infos()
        .iter()
        .zip(output.glyph_positions())
        .map(|(g, p)| GlyphPosition {
            glyph: g.glyph_id,
            x: (f64::from(p.x_offset) * scale).round_ties_even() as i64,
            y: (f64::from(p.y_offset) * scale).round_ties_even() as i64,
            advance: (f64::from(p.x_advance) * scale).round_ties_even() as i64,
        })
        .collect())
}
fn pixel(value: impl Into<i64>) -> i32 {
    let value = value.into();
    ((value + 32) & -64) as i32 / 64
}
pub fn text_bounds(text: &str, size: u32) -> Result<(i32, i32, i32, i32)> {
    with_face(size, |face, data| {
        let glyphs = cta_glyphs(text, size, face, data)?;
        let (mut position, mut left, mut right, mut bottom, mut top) =
            (0_i64, 0_i32, 0_i32, 0_i32, 0_i32);
        for g in &glyphs {
            let x = pixel(position + g.x);
            let y = pixel(g.y);
            position += g.advance;
            right = right.max(pixel(position));
            face.load_glyph(g.glyph, LoadFlag::DEFAULT)
                .map_err(font_error)?;
            let glyph = face.glyph().get_glyph().map_err(font_error)?;
            let bbox = glyph.get_cbox(freetype::ffi::FT_GLYPH_BBOX_PIXELS);
            left = left.min(bbox.xMin as i32 + x);
            right = right.max(bbox.xMax as i32 + x);
            top = top.max(bbox.yMax as i32 + y);
            bottom = bottom.min(bbox.yMin as i32 + y);
        }
        let ascent = if glyphs.is_empty() {
            0
        } else {
            face.size_metrics()
                .map(|m| pixel(m.ascender))
                .ok_or_else(|| font_error("size metrics missing"))?
        };
        Ok((left, ascent - top, right, ascent - bottom))
    })
}
fn width(text: &str, size: u32) -> Result<i32> {
    let b = text_bounds(text, size)?;
    Ok(b.2 - b.0)
}
fn wrap(text: &str, size: u32, max_width: i32) -> Result<Vec<String>> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text
        .split(douyin_domain::text::is_python_whitespace)
        .filter(|word| !word.is_empty())
    {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if width(&candidate, size)? <= max_width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        let mut clusters: Vec<String> = Vec::new();
        for ch in word.chars() {
            if canonical_combining_class(ch) != 0 && !clusters.is_empty() {
                if let Some(last) = clusters.last_mut() {
                    last.push(ch)
                }
            } else {
                clusters.push(ch.to_string())
            }
        }
        for cluster in clusters {
            let candidate = format!("{current}{cluster}");
            if !current.is_empty() && width(&candidate, size)? > max_width {
                lines.push(std::mem::take(&mut current));
                current = cluster;
            } else {
                current = candidate
            }
        }
    }
    if !current.is_empty() {
        lines.push(current)
    }
    Ok(lines)
}
#[derive(Clone, PartialEq, Eq)]
struct LayoutKey {
    font: Option<PathBuf>,
    text: String,
    width: u32,
    height: u32,
    requested_size: u32,
    position: String,
}
#[derive(Default)]
struct LayoutCache {
    entries: VecDeque<(LayoutKey, CTALayout)>,
}
impl LayoutCache {
    fn get(&mut self, key: &LayoutKey) -> Option<CTALayout> {
        let index = self.entries.iter().position(|entry| entry.0 == *key)?;
        let entry = self.entries.remove(index)?;
        let result = entry.1.clone();
        self.entries.push_back(entry);
        Some(result)
    }
    fn insert(&mut self, key: LayoutKey, value: CTALayout) {
        if let Some(index) = self.entries.iter().position(|entry| entry.0 == key) {
            self.entries.remove(index);
        }
        if self.entries.len() == 256 {
            self.entries.pop_front();
        }
        self.entries.push_back((key, value));
    }
}
fn layout_cache() -> &'static Mutex<LayoutCache> {
    static CACHE: OnceLock<Mutex<LayoutCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LayoutCache::default()))
}
/// Clear the shared layout LRU as original layout_cta.cache_clear does.
#[cfg(feature = "benchmark-support")]
pub fn benchmark_cache_clear_layout() -> Result<()> {
    layout_cache()
        .lock()
        .map_err(|_| MediaError::runtime("CTA layout cache lock poisoned"))?
        .entries
        .clear();
    Ok(())
}
/// Original layout_cta has a thread-safe 256-entry LRU. Keep results bounded and
/// return owned clones so a caller cannot mutate a later caller's cached layout.
pub fn layout_cta(
    text: &str,
    width: u32,
    height: u32,
    requested_size: u32,
    position: &str,
) -> Result<CTALayout> {
    validate_layout(text, width, height, requested_size, position)?;
    let key = LayoutKey {
        font: if douyin_domain::text::strip(text).is_empty() {
            None
        } else {
            Some(selected_font()?)
        },
        text: text.to_owned(),
        width,
        height,
        requested_size,
        position: position.to_owned(),
    };
    let cache = layout_cache();
    let lock_error = |_| MediaError::runtime("CTA layout cache lock poisoned");
    if let Some(layout) = cache.lock().map_err(lock_error)?.get(&key) {
        return Ok(layout);
    }
    let layout = layout_cta_uncached(text, width, height, requested_size, position)?;
    cache
        .lock()
        .map_err(lock_error)?
        .insert(key, layout.clone());
    Ok(layout)
}
fn validate_layout(
    text: &str,
    width: u32,
    height: u32,
    requested_size: u32,
    position: &str,
) -> Result<()> {
    if text.chars().count() > 140 {
        return Err(MediaError::value("CTA tối đa 140 ký tự."));
    }
    if width < 256
        || height < 256
        || !(18..=90).contains(&requested_size)
        || !matches!(position, "bottom" | "center")
    {
        return Err(MediaError::value("Khung/kích thước CTA không hợp lệ."));
    }
    Ok(())
}
fn layout_cta_uncached(
    text: &str,
    width: u32,
    height: u32,
    requested_size: u32,
    position: &str,
) -> Result<CTALayout> {
    if douyin_domain::text::strip(text).is_empty() {
        return Ok(CTALayout {
            font_size: requested_size,
            lines: Vec::new(),
            background: None,
            reduced: false,
        });
    }
    let pad = 8.max((f64::from(width) * 0.05) as i32);
    let inset = ((f64::from(width) * 0.02) as i32).clamp(6, 20);
    let margin = 8.max((f64::from(width.min(height)) * 0.05) as i32);
    let inner = width as i32 - 2 * (pad + inset);
    let available = (height / 2) as i32;
    let mut best = None;
    let (mut low, mut high) = (10, requested_size);
    while low <= high {
        let size = (low + high) / 2;
        let lines = wrap(text, size, inner)?;
        let boxes = lines
            .iter()
            .map(|s| text_bounds(s, size))
            .collect::<Result<Vec<_>>>()?;
        let gap = 2.max((size / 4) as i32);
        let body = boxes.iter().map(|b| b.3 - b.1).sum::<i32>()
            + gap * lines.len().saturating_sub(1) as i32;
        let fits = body + 2 * inset <= available && boxes.iter().all(|b| b.2 - b.0 <= inner);
        if fits {
            best = Some((size, lines, boxes, body, gap));
            low = size + 1;
        } else {
            high = size - 1;
        }
    }
    let Some((size, lines, boxes, body, gap)) = best else {
        return Err(MediaError::value(
            "CTA không vừa khung. Hãy rút ngắn nội dung hoặc chọn khung lớn hơn.",
        ));
    };
    let panel = body + 2 * inset;
    let top = if position == "center" {
        (height as i32 - panel) / 2
    } else {
        height as i32 - margin - panel
    };
    let mut y = top + inset;
    let x = pad + inset;
    let mut positioned = Vec::new();
    for (text, b) in lines.into_iter().zip(boxes) {
        let h = b.3 - b.1;
        positioned.push(TextLine {
            text,
            x: x - b.0,
            y: y - b.1,
            bounds: (x, y, x + b.2 - b.0, y + h),
        });
        y += h + gap;
    }
    Ok(CTALayout {
        font_size: size,
        lines: positioned,
        background: Some((pad, top, width as i32 - pad, top + panel)),
        reduced: size < requested_size,
    })
}
pub fn parse_color(value: &str) -> Result<[u8; 3]> {
    if value.len() != 7 || !value.starts_with('#') {
        return Err(MediaError::value("Màu CTA phải ở dạng #RRGGBB."));
    }
    let bytes =
        hex::decode(&value[1..]).map_err(|_| MediaError::value("Màu CTA phải ở dạng #RRGGBB."))?;
    Ok([bytes[0], bytes[1], bytes[2]])
}
fn rounded_rectangle(
    image: &mut RgbaImage,
    bounds: (i32, i32, i32, i32),
    radius: i32,
    color: Rgba<u8>,
) {
    let (x0, y0, x1, y1) = bounds;
    let radius = radius.max(0).min((x1 - x0) / 2).min((y1 - y0) / 2);
    for y in y0.max(0)..=y1.min(image.height() as i32 - 1) {
        for x in x0.max(0)..=x1.min(image.width() as i32 - 1) {
            let dx = if x < x0 + radius {
                x0 + radius - x
            } else if x > x1 - radius {
                x - (x1 - radius)
            } else {
                0
            };
            let dy = if y < y0 + radius {
                y0 + radius - y
            } else if y > y1 - radius {
                y - (y1 - radius)
            } else {
                0
            };
            if dx * dx + dy * dy <= radius * radius {
                image.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}
fn div255(value: u32) -> u8 {
    let tmp = value + 128;
    ((tmp + (tmp >> 8)) >> 8) as u8
}
pub fn draw_text(
    image: &mut RgbaImage,
    text: &str,
    x: i32,
    y: i32,
    size: u32,
    color: Rgba<u8>,
) -> Result<()> {
    draw_text_inner(image, text, x, y, size, color, None)
}
pub fn draw_text_with_font(
    image: &mut RgbaImage,
    text: &str,
    x: i32,
    y: i32,
    size: u32,
    color: Rgba<u8>,
    font: &Path,
) -> Result<()> {
    draw_text_inner(image, text, x, y, size, color, Some(font))
}
fn draw_text_inner(
    image: &mut RgbaImage,
    text: &str,
    x: i32,
    y: i32,
    size: u32,
    color: Rgba<u8>,
    font: Option<&Path>,
) -> Result<()> {
    with_face_for(size, font, |face, data| {
        let shaped = if font.is_some() {
            glyphs(text, size, data)?
        } else {
            cta_glyphs(text, size, face, data)?
        };
        let ascent = face
            .size_metrics()
            .map(|m| pixel(m.ascender))
            .ok_or_else(|| font_error("size metrics missing"))?;
        let mut position = 0;
        for g in shaped {
            let gx = x + pixel(position + g.x);
            let gy = y + ascent - pixel(g.y);
            position += g.advance;
            face.load_glyph(g.glyph, LoadFlag::DEFAULT)
                .map_err(font_error)?;
            face.glyph()
                .render_glyph(freetype::RenderMode::Normal)
                .map_err(font_error)?;
            let slot = face.glyph();
            let bitmap = slot.bitmap();
            let pixels = bitmap.buffer();
            let pitch = bitmap.pitch().unsigned_abs() as usize;
            for row in 0..bitmap.rows() {
                for col in 0..bitmap.width() {
                    let px = gx + slot.bitmap_left() + col;
                    let py = gy - slot.bitmap_top() + row;
                    if px < 0 || py < 0 || px >= image.width() as i32 || py >= image.height() as i32
                    {
                        continue;
                    }
                    let offset = row as usize * pitch + col as usize;
                    if offset >= pixels.len() {
                        return Err(font_error("glyph bitmap incomplete"));
                    }
                    let mask = u32::from(pixels[offset]);
                    let dst = image.get_pixel_mut(px as u32, py as u32);
                    for c in 0..4 {
                        dst[c] =
                            div255(u32::from(color[c]) * mask + u32::from(dst[c]) * (255 - mask));
                    }
                }
            }
        }
        Ok(())
    })
}
pub fn overlay_image(preset: &crate::render::EditPreset) -> Result<RgbaImage> {
    let mut image = RgbaImage::new(preset.width, preset.height);
    let layout = layout_cta(
        &preset.cta,
        preset.width,
        preset.height,
        preset.cta_font_size,
        &preset.cta_position,
    )?;
    if let Some(bg) = layout.background {
        let color = parse_color(&preset.cta_background)?;
        rounded_rectangle(
            &mut image,
            bg,
            24.min((bg.3 - bg.1) / 4),
            Rgba([color[0], color[1], color[2], 180]),
        );
        let fg = parse_color(&preset.cta_foreground)?;
        for line in layout.lines {
            draw_text(
                &mut image,
                &line.text,
                line.x,
                line.y,
                layout.font_size,
                Rgba([fg[0], fg[1], fg[2], 255]),
            )?;
        }
    }
    if !preset.original_url.is_empty() {
        let source = if preset.original_url.starts_with("local://") {
            "Video tự quay"
        } else if preset.original_url.contains("douyin.com") {
            "Nguồn: Douyin"
        } else {
            "Nguồn: Video"
        };
        let pad = (f64::from(preset.width) * 0.05) as i32;
        rounded_rectangle(
            &mut image,
            (pad, pad, preset.width as i32 - pad, pad + 64),
            12,
            Rgba([0, 0, 0, 160]),
        );
        draw_text(
            &mut image,
            source,
            pad + 12,
            pad + 9,
            29,
            Rgba([255, 255, 255, 255]),
        )?;
    }
    Ok(image)
}
pub fn make_overlay(preset: &crate::render::EditPreset, target: &Path) -> Result<()> {
    let mut design = preset.clone();
    if let Some((w, h)) = preset.overlay_size {
        design.width = w;
        design.height = h;
        design.overlay_size = None;
    }
    let image = overlay_image(&design)?;
    let image = if image.dimensions() != (preset.width, preset.height) {
        image::imageops::resize(
            &image,
            preset.width,
            preset.height,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        image
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?
    }
    image.save(target)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_text_fits() {
        let text = "Tìm sản phẩm trong phần mô tả và kiểm tra thông tin trước khi đặt hàng — đủ các chữ cuối cùng";
        let l = layout_cta(text, 360, 640, 90, "bottom").unwrap();
        let actual = l
            .lines
            .iter()
            .map(|l| {
                l.text
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>()
            })
            .collect::<String>();
        assert_eq!(
            actual,
            text.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
        );
        for line in l.lines {
            assert!(line.bounds.0 >= 0 && line.bounds.2 <= 360 && line.bounds.3 <= 640)
        }
    }
    #[test]
    fn layout_lru_is_bounded_promotes_hits_and_does_not_share_mutable_results() {
        let value = layout_cta("Giữ nguyên đủ nội dung", 360, 640, 40, "bottom").unwrap();
        let key = |index| LayoutKey {
            font: Some(PathBuf::from("fixture.ttf")),
            text: format!("CTA {index}"),
            width: 360,
            height: 640,
            requested_size: 40,
            position: "bottom".into(),
        };
        let mut cache = LayoutCache::default();
        for index in 0..256 {
            cache.insert(key(index), value.clone());
        }
        let mut owned = cache.get(&key(0)).unwrap();
        owned.lines.clear();
        cache.insert(key(256), value.clone());
        assert_eq!(cache.entries.len(), 256);
        assert!(cache.get(&key(1)).is_none());
        assert_eq!(cache.get(&key(0)), Some(value.clone()));
        assert_eq!(cache.get(&key(256)), Some(value));
    }
    #[test]
    fn original_python_separator_whitespace_stays_blank_or_separates_words() {
        for separator in ['\u{1c}', '\u{1d}', '\u{1e}', '\u{1f}'] {
            let blank = layout_cta(&separator.to_string(), 360, 640, 40, "bottom").unwrap();
            assert!(blank.lines.is_empty());
            assert_eq!(blank.background, None);
            assert_eq!(
                layout_cta(&format!("A{separator}B"), 360, 640, 40, "bottom").unwrap(),
                layout_cta("A B", 360, 640, 40, "bottom").unwrap()
            );
        }
    }
    #[test]
    fn default_candidate_fallback_skips_existing_but_unloadable_font() {
        let root = tempfile::tempdir().unwrap();
        let invalid = root.path().join("invalid.ttf");
        std::fs::write(&invalid, b"not a font").unwrap();
        let valid = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../reference/media/fonts/DejaVuSans.ttf");
        assert_eq!(
            first_loadable_font(std::slice::from_ref(&invalid)).unwrap(),
            None
        );
        assert_eq!(
            first_loadable_font(&[invalid, valid.clone()]).unwrap(),
            Some(valid)
        );
    }
    #[cfg(feature = "benchmark-support")]
    #[test]
    fn developer_counters_measure_real_face_creation_and_cache_clearing() {
        benchmark_cache_clear_fonts();
        benchmark_cache_clear_layout().unwrap();
        assert_eq!(benchmark_font_loads(), 0);
        let expected = layout_cta("Đo thật cache font", 720, 1280, 90, "bottom").unwrap();
        let loaded = benchmark_font_loads();
        assert!(loaded > 0);
        benchmark_cache_clear_layout().unwrap();
        assert_eq!(
            layout_cta("Đo thật cache font", 720, 1280, 90, "bottom").unwrap(),
            expected
        );
        assert_eq!(benchmark_font_loads(), loaded);
        benchmark_cache_clear_fonts();
        assert_eq!(benchmark_font_loads(), 0);
        // A retained layout needs no face; clearing that layout forces real reloads.
        assert_eq!(
            layout_cta("Đo thật cache font", 720, 1280, 90, "bottom").unwrap(),
            expected
        );
        assert_eq!(benchmark_font_loads(), 0);
        benchmark_cache_clear_layout().unwrap();
        assert_eq!(
            layout_cta("Đo thật cache font", 720, 1280, 90, "bottom").unwrap(),
            expected
        );
        assert_eq!(benchmark_font_loads(), loaded);
    }
}
