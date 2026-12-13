//! Faithful RapidOCR three-stage pipeline using the same native ONNX/OpenCV/Clipper engines.
//! Model inference is local. No Python modules, remote image URLs or model downloads are used.
use super::{OCRDetection, OCRModels, chinese_regions};
use crate::{MaskRegion, MediaError, Result, render::MediaContext};
use image::RgbImage;
use ndarray::Array4;
use opencv::{
    core::{self, CV_8UC1, Mat, Point, Point2f, Rect, Scalar, Size, Vector},
    imgproc,
    prelude::*,
};
opencv::opencv_branch_5! {use opencv::geometry as cv_geometry;}
opencv::not_opencv_branch_5! {use opencv::imgproc as cv_geometry;}
use geo_clipper::{Clipper, EndType, JoinType};
use geo_types::{Coord, LineString, Polygon};
use ort::{environment::Environment, session::Session, value::Tensor};
use std::{path::Path, sync::Mutex};
fn error(e: impl std::fmt::Display) -> MediaError {
    MediaError::runtime(format!("Không khởi tạo/chạy được OCR offline: {e}"))
}
struct Sessions {
    detector: Session,
    classifier: Session,
    recognizer: Session,
}
pub struct NativeOCR {
    sessions: Mutex<Sessions>,
    dictionary: Vec<String>,
    _environment: Environment,
}
impl NativeOCR {
    pub fn new(ctx: &MediaContext, models: &OCRModels) -> Result<Self> {
        models.verify(ctx)?;
        let native_version = core::get_version_string().map_err(error)?;
        let ipp = core::get_ipp_version().map_err(error)?;
        if native_version != "5.1.0"
            || !ipp.contains("2026.1.0")
            || !core::use_ipp().map_err(error)?
        {
            return Err(error(format!(
                "OCR cần OpenCV 5.1.0 + IPP 2026.1.0 cùng bản đóng gói; hiện có {native_version} / {ipp}"
            )));
        }

        let environment = super::onnx_environment(models.runtime.as_deref())?;
        let load = |path: &Path| -> Result<Session> {
            Session::builder(&environment)
                .map_err(error)?
                .with_intra_threads(ctx.threads)
                .map_err(error)?
                .with_inter_threads(1)
                .map_err(error)?
                .with_memory_pattern(false)
                .map_err(error)?
                .commit_from_file(path)
                .map_err(error)
        };
        let detector = load(&models.detector)?;
        let classifier = load(&models.classifier)?;
        let recognizer = load(&models.recognizer)?;
        let raw = if models.dictionary.is_file() {
            std::fs::read_to_string(&models.dictionary)?
        } else {
            recognizer
                .metadata()
                .map_err(error)?
                .custom("character")
                .ok_or_else(|| error("OCR recognition dictionary is absent from model metadata"))?
        };
        let mut dictionary = raw.lines().map(str::to_owned).collect::<Vec<_>>();
        dictionary.push(" ".into());
        dictionary.insert(0, "blank".into());
        Ok(Self {
            sessions: Mutex::new(Sessions {
                detector,
                classifier,
                recognizer,
            }),
            dictionary,
            _environment: environment,
        })
    }
    pub fn detect(
        &self,
        ctx: &MediaContext,
        frame: &Path,
        min_confidence: f64,
    ) -> Result<Vec<MaskRegion>> {
        if !frame.is_file() {
            return Err(MediaError::missing(frame));
        }
        if !(0.0..=1.0).contains(&min_confidence) {
            return Err(MediaError::value(
                "Ngưỡng tin cậy OCR phải nằm trong khoảng 0..1.",
            ));
        }
        let image = image::open(frame)?.to_rgb8();
        let (w, h) = image.dimensions();
        let detections = self.recognize(ctx, &image)?;
        chinese_regions(&detections, w, h, min_confidence)
    }
    pub fn recognize(&self, ctx: &MediaContext, image: &RgbImage) -> Result<Vec<OCRDetection>> {
        self.recognize_inner(ctx, image, None)
    }
    pub fn recognize_with_trace(
        &self,
        ctx: &MediaContext,
        image: &RgbImage,
        trace: &Path,
    ) -> Result<Vec<OCRDetection>> {
        std::fs::create_dir_all(trace)?;
        self.recognize_inner(ctx, image, Some(trace))
    }
    fn recognize_inner(
        &self,
        ctx: &MediaContext,
        image: &RgbImage,
        trace: Option<&Path>,
    ) -> Result<Vec<OCRDetection>> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| error("OCR inference lock poisoned"))?;
        ctx.check()?;
        let (original_width, original_height) = image.dimensions();
        if original_width == 0 || original_height == 0 {
            return Err(MediaError::value("Kích thước ảnh OCR không hợp lệ."));
        }
        let input = Mat::from_slice(image.as_raw()).map_err(error)?;
        let input = input.reshape(3, original_height as i32).map_err(error)?;
        let mut working = Mat::default();
        imgproc::cvt_color_def(&input, &mut working, imgproc::COLOR_RGB2BGR).map_err(error)?;
        let (mut ratio_h, mut ratio_w) = (1.0_f64, 1.0_f64);
        if working.cols().max(working.rows()) > 2000 {
            let (h, w) = (working.rows(), working.cols());
            let scale = 2000.0 / f64::from(w.max(h));
            working = resize(
                &working,
                multiple32(f64::from(w) * scale),
                multiple32(f64::from(h) * scale),
            )?;
            ratio_h = f64::from(h) / f64::from(working.rows());
            ratio_w = f64::from(w) / f64::from(working.cols());
        }
        if working.cols().min(working.rows()) < 30 {
            let (h, w) = (working.rows(), working.cols());
            let scale = 30.0 / f64::from(w.min(h));
            working = resize(
                &working,
                multiple32(f64::from(w) * scale),
                multiple32(f64::from(h) * scale),
            )?;
            ratio_h = f64::from(h) / f64::from(working.rows());
            ratio_w = f64::from(w) / f64::from(working.cols());
        }
        let (h, w) = (working.rows(), working.cols());
        let padding = if h <= 30 || f64::from(w) / f64::from(h) > 8.0 {
            (((w / 8).max(30) * 2) - h).abs() / 2
        } else {
            0
        };
        if padding > 0 {
            let mut padded = Mat::default();
            core::copy_make_border(
                &working,
                &mut padded,
                padding,
                padding,
                0,
                0,
                core::BORDER_CONSTANT,
                Scalar::all(0.0),
            )
            .map_err(error)?;
            working = padded;
        }
        let (w, h) = (working.cols(), working.rows());
        let scale = if w.min(h) < 736 {
            736.0 / f64::from(w.min(h))
        } else {
            1.0
        };
        let resized = resize(
            &working,
            multiple32(f64::from(w) * scale),
            multiple32(f64::from(h) * scale),
        )?;
        let input = normalize_detection(&resized)?;
        ctx.check()?;
        let (shape, prediction) = infer(&mut sessions.detector, input)?;
        if shape.len() != 4 || shape[0] != 1 || shape[1] != 1 {
            return Err(error(format!("OCR detection shape mismatch: {shape:?}")));
        }
        let mut boxes = postprocess(&prediction, shape[3] as i32, shape[2] as i32, w, h)?;
        // RapidOCR groups adjacent top edges less than ten pixels apart, then orders x within each line.
        boxes.sort_by(|a, b| a[0].y.total_cmp(&b[0].y));
        let mut line = 0;
        let mut previous = None;
        let mut keyed = Vec::new();
        for b in boxes {
            let y = b[0].y;
            if previous.is_some_and(|p| y - p >= 10.0) {
                line += 1
            }
            previous = Some(y);
            keyed.push((line, b));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1[0].x.total_cmp(&b.1[0].x)));
        let boxes = keyed.into_iter().map(|(_, b)| b).collect::<Vec<_>>();
        if boxes.is_empty() {
            return Ok(Vec::new());
        }
        let mut crops = boxes
            .iter()
            .map(|b| crop(&working, b))
            .collect::<Result<Vec<_>>>()?;
        if let Some(trace) = trace {
            for (i, crop) in crops.iter().enumerate() {
                std::fs::write(
                    trace.join(format!("crop-{i}.bgr")),
                    crop.data_bytes().map_err(error)?,
                )?;
                std::fs::write(
                    trace.join(format!("crop-{i}.json")),
                    serde_json::to_vec(&[crop.rows(), crop.cols()])?,
                )?;
            }
        }
        let mut indices = (0..crops.len()).collect::<Vec<_>>();
        indices.sort_by(|&a, &b| {
            (f64::from(crops[a].cols()) / f64::from(crops[a].rows()))
                .total_cmp(&(f64::from(crops[b].cols()) / f64::from(crops[b].rows())))
        });
        for batch in indices.chunks(6) {
            ctx.check()?;
            let input = normalize_crops(&crops, batch, 48, 192, false)?;
            let (shape, probability) = infer(&mut sessions.classifier, input)?;
            if shape != [batch.len() as i64, 2] {
                return Err(error("OCR classifier output shape mismatch"));
            }
            for (i, &index) in batch.iter().enumerate() {
                if probability[i * 2 + 1] > probability[i * 2] && probability[i * 2 + 1] > 0.9 {
                    let mut rotated = Mat::default();
                    core::rotate(&crops[index], &mut rotated, core::ROTATE_180).map_err(error)?;
                    crops[index] = rotated;
                }
            }
        }
        let mut detections: Vec<Option<OCRDetection>> = vec![None; boxes.len()];
        for batch in indices.chunks(6) {
            ctx.check()?;
            let input = normalize_crops(&crops, batch, 48, 320, true)?;
            if let Some(trace) = trace {
                let mut bytes = Vec::new();
                for n in &input {
                    bytes.extend_from_slice(&n.to_le_bytes());
                }
                std::fs::write(trace.join(format!("rec-{}.f32", batch[0])), bytes)?;
                std::fs::write(
                    trace.join(format!("rec-{}.json", batch[0])),
                    serde_json::to_vec(input.shape())?,
                )?;
            }
            let (shape, prediction) = infer(&mut sessions.recognizer, input)?;
            if let Some(trace) = trace {
                let mut bytes = Vec::new();
                for n in &prediction {
                    bytes.extend_from_slice(&n.to_le_bytes());
                }
                std::fs::write(trace.join(format!("pred-{}.f32", batch[0])), bytes)?;
                std::fs::write(
                    trace.join(format!("pred-{}.json", batch[0])),
                    serde_json::to_vec(&shape)?,
                )?;
            }
            if shape.len() != 3
                || shape[0] != batch.len() as i64
                || shape[2] as usize != self.dictionary.len()
            {
                return Err(error(format!(
                    "OCR recognition output shape/dictionary mismatch: {shape:?} vs {}",
                    self.dictionary.len()
                )));
            }
            let steps = shape[1] as usize;
            let classes = shape[2] as usize;
            for (i, &index) in batch.iter().enumerate() {
                let mut previous = usize::MAX;
                let mut text = String::new();
                let mut confidences = Vec::new();
                for t in 0..steps {
                    let probabilities =
                        &prediction[(i * steps + t) * classes..(i * steps + t + 1) * classes];
                    let mut best = 0;
                    for c in 1..classes {
                        if probabilities[c] > probabilities[best] {
                            best = c
                        }
                    }
                    if best != 0 && best != previous {
                        text.push_str(&self.dictionary[best]);
                        confidences.push(
                            douyin_domain::numbers::round_float(f64::from(probabilities[best]), 5)
                                .map_err(error)?,
                        );
                    }
                    previous = best;
                }
                let confidence = if confidences.is_empty() {
                    0.0
                } else {
                    ((numpy_sum_f64(&confidences) / confidences.len() as f64) * 100000.0)
                        .round_ties_even()
                        / 100000.0
                };
                if text.trim().is_empty() || confidence < 0.5 {
                    continue;
                }
                let mut corners = [[0.; 2]; 4];
                for (p, point) in corners.iter_mut().zip(&boxes[index]) {
                    p[0] = f64::from((f64::from(point.x) * ratio_w) as f32)
                        .clamp(0., f64::from(original_width));
                    p[1] = f64::from(((f64::from(point.y) - f64::from(padding)) * ratio_h) as f32)
                        .clamp(0., f64::from(original_height));
                }
                detections[index] = Some(OCRDetection {
                    corners,
                    text,
                    confidence,
                });
            }
        }
        ctx.check()?;
        Ok(detections.into_iter().flatten().collect())
    }
}
fn numpy_sum_f64(values: &[f64]) -> f64 {
    if values.len() < 8 {
        let mut result = -0.0_f64;
        for v in values {
            result += v
        }
        result
    } else if values.len() <= 128 {
        let mut r = [0.0_f64; 8];
        r.copy_from_slice(&values[..8]);
        let mut i = 8;
        while i + 8 <= values.len() {
            for k in 0..8 {
                r[k] += values[i + k]
            }
            i += 8
        }
        let mut result = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < values.len() {
            result += values[i];
            i += 1
        }
        result
    } else {
        let mut n = values.len() / 2;
        n -= n % 8;
        numpy_sum_f64(&values[..n]) + numpy_sum_f64(&values[n..])
    }
}
fn infer(session: &mut Session, input: Array4<f32>) -> Result<(Vec<i64>, Vec<f32>)> {
    let tensor = Tensor::from_array(input).map_err(error)?;
    let outputs = session.run(ort::inputs![tensor]).map_err(error)?;
    let (shape, data) = outputs[0].try_extract_tensor::<f32>().map_err(error)?;
    Ok((shape.to_vec(), data.to_vec()))
}
fn multiple32(value: f64) -> i32 {
    ((value.floor() / 32.0).round_ties_even() as i32) * 32
}
fn resize(image: &Mat, w: i32, h: i32) -> Result<Mat> {
    if w <= 0 || h <= 0 {
        return Err(error("resize_w or resize_h is less than or equal to 0"));
    }
    let mut target = Mat::default();
    imgproc::resize(
        image,
        &mut target,
        Size::new(w, h),
        0.0,
        0.0,
        imgproc::INTER_LINEAR,
    )
    .map_err(error)?;
    Ok(target)
}
fn normalize_detection(image: &Mat) -> Result<Array4<f32>> {
    let (h, w) = (image.rows() as usize, image.cols() as usize);
    let pixels = image.data_bytes().map_err(error)?;
    Ok(Array4::from_shape_fn((1, 3, h, w), |(_, c, y, x)| {
        let value = pixels[(y * w + x) * 3 + c] as f32;
        (f64::from(value * (1.0_f32 / 255.0)) - 0.5) / 0.5
    })
    .mapv(|v| v as f32))
}
fn normalize_crops(
    crops: &[Mat],
    indices: &[usize],
    height: usize,
    base_width: usize,
    dynamic: bool,
) -> Result<Array4<f32>> {
    let ratio = indices
        .iter()
        .map(|&i| f64::from(crops[i].cols()) / f64::from(crops[i].rows()))
        .fold(base_width as f64 / height as f64, f64::max);
    let width = if dynamic {
        (height as f64 * ratio) as usize
    } else {
        base_width
    };
    let mut input = Array4::zeros((indices.len(), 3, height, width));
    for (batch, &index) in indices.iter().enumerate() {
        let crop = &crops[index];
        let rw = ((height as f64 * f64::from(crop.cols()) / f64::from(crop.rows())).ceil()
            as usize)
            .min(width)
            .max(1);
        let resized = resize(crop, rw as i32, height as i32)?;
        let pixels = resized.data_bytes().map_err(error)?;
        for y in 0..height {
            for x in 0..rw {
                for c in 0..3 {
                    input[[batch, c, y, x]] =
                        (pixels[(y * rw + x) * 3 + c] as f32 / 255.0 - 0.5) / 0.5;
                }
            }
        }
    }
    Ok(input)
}
fn distance(a: &Point2f, b: &Point2f) -> f64 {
    f64::from((a.x - b.x).hypot(a.y - b.y))
}
fn mini_box(points: &Vector<Point2f>) -> Result<([Point2f; 4], f32)> {
    let rect = cv_geometry::min_area_rect(points).map_err(error)?;
    let mut points = [Point2f::default(); 4];
    rect.points(&mut points).map_err(error)?;
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    let (a, d) = if points[1].y > points[0].y {
        (0, 1)
    } else {
        (1, 0)
    };
    let (b, c) = if points[3].y > points[2].y {
        (2, 3)
    } else {
        (3, 2)
    };
    Ok((
        [points[a], points[b], points[c], points[d]],
        rect.size.width.min(rect.size.height),
    ))
}
fn box_score(probability: &Mat, points: &[Point2f; 4]) -> Result<f64> {
    let x0 = (points
        .iter()
        .map(|p| p.x)
        .fold(f32::INFINITY, f32::min)
        .floor() as i32)
        .clamp(0, probability.cols() - 1);
    let x1 = (points
        .iter()
        .map(|p| p.x)
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil() as i32)
        .clamp(0, probability.cols() - 1);
    let y0 = (points
        .iter()
        .map(|p| p.y)
        .fold(f32::INFINITY, f32::min)
        .floor() as i32)
        .clamp(0, probability.rows() - 1);
    let y1 = (points
        .iter()
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max)
        .ceil() as i32)
        .clamp(0, probability.rows() - 1);
    let mut mask =
        Mat::new_rows_cols_with_default(y1 - y0 + 1, x1 - x0 + 1, CV_8UC1, Scalar::all(0.0))
            .map_err(error)?;
    let polygon = Vector::<Point>::from_iter(
        points
            .iter()
            .map(|p| Point::new((p.x - x0 as f32) as i32, (p.y - y0 as f32) as i32)),
    );
    let polygons = Vector::<Vector<Point>>::from_iter([polygon]);
    imgproc::fill_poly_def(&mut mask, &polygons, Scalar::all(1.0)).map_err(error)?;
    let values =
        Mat::roi(probability, Rect::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1)).map_err(error)?;
    Ok(core::mean(&values, &mask).map_err(error)?[0])
}
fn unclip(points: &[Point2f; 4]) -> Result<Vector<Point2f>> {
    let mut area = 0.0;
    let mut perimeter = 0.0;
    for i in 0..4 {
        let a = &points[i];
        let b = &points[(i + 1) % 4];
        area += f64::from(a.x) * f64::from(b.y) - f64::from(b.x) * f64::from(a.y);
        perimeter += (f64::from(a.x) - f64::from(b.x)).hypot(f64::from(a.y) - f64::from(b.y));
    }
    if perimeter == 0.0 {
        return Err(error("OCR polygon has zero perimeter"));
    }
    let delta = area.abs() * 0.5 * 1.6 / perimeter;
    let polygon = Polygon::new(
        LineString::new(
            points
                .iter()
                .map(|p| Coord {
                    x: f64::from(p.x),
                    y: f64::from(p.y),
                })
                .collect(),
        ),
        Vec::new(),
    );
    let expanded = polygon.offset(delta, JoinType::Round(0.25), EndType::ClosedPolygon, 1.0);
    let mut result = Vector::new();
    for polygon in expanded.0 {
        let coordinates = &polygon.exterior().0;
        let end = if coordinates.len() > 1 && coordinates.first() == coordinates.last() {
            coordinates.len() - 1
        } else {
            coordinates.len()
        };
        for p in &coordinates[..end] {
            result.push(Point2f::new(p.x as f32, p.y as f32))
        }
    }
    Ok(result)
}
fn postprocess(
    probability: &[f32],
    width: i32,
    height: i32,
    dest_width: i32,
    dest_height: i32,
) -> Result<Vec<[Point2f; 4]>> {
    let source = Mat::from_slice(probability).map_err(error)?;
    let source = source
        .reshape(1, height)
        .map_err(error)?
        .try_clone()
        .map_err(error)?;
    let pixels: Vec<u8> = probability
        .iter()
        .map(|&p| if p > 0.3 { 1 } else { 0 })
        .collect();
    let bitmap = Mat::from_slice(&pixels).map_err(error)?;
    let bitmap = bitmap.reshape(1, height).map_err(error)?;
    let kernel = Mat::new_rows_cols_with_default(2, 2, CV_8UC1, Scalar::all(1.0)).map_err(error)?;
    let mut dilated = Mat::default();
    imgproc::dilate_def(&bitmap, &mut dilated, &kernel).map_err(error)?;
    let mut contours = Vector::<Vector<Point>>::new();
    imgproc::find_contours_def(
        &dilated,
        &mut contours,
        imgproc::RETR_LIST,
        imgproc::CHAIN_APPROX_SIMPLE,
    )
    .map_err(error)?;
    let mut boxes = Vec::new();
    for contour in contours.into_iter().take(1000) {
        let points = Vector::<Point2f>::from_iter(
            contour
                .into_iter()
                .map(|p| Point2f::new(p.x as f32, p.y as f32)),
        );
        let (q, side) = mini_box(&points)?;
        if side < 3.0 {
            continue;
        }
        let score = box_score(&source, &q)?;
        if score < 0.5 {
            continue;
        }
        let expanded = unclip(&q)?;
        if expanded.len() < 3 {
            continue;
        }
        let (mut q, side) = mini_box(&expanded)?;
        if side < 5.0 {
            continue;
        }
        for p in &mut q {
            p.x = ((p.x as f64 / width as f64 * dest_width as f64).round_ties_even() as i32)
                .clamp(0, dest_width) as f32;
            p.y = ((p.y as f64 / height as f64 * dest_height as f64).round_ties_even() as i32)
                .clamp(0, dest_height) as f32;
        }
        q.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut left = [q[0], q[1]];
        left.sort_by(|a, b| a.y.total_cmp(&b.y));
        let mut right = [q[2], q[3]];
        right.sort_by(|a, b| a.y.total_cmp(&b.y));
        let mut q = [left[0], right[0], right[1], left[1]];
        for p in &mut q {
            p.x = p.x.clamp(0., (dest_width - 1) as f32);
            p.y = p.y.clamp(0., (dest_height - 1) as f32);
        }
        if distance(&q[0], &q[1]) as i32 <= 3 || distance(&q[0], &q[3]) as i32 <= 3 {
            continue;
        }
        boxes.push(q)
    }
    Ok(boxes)
}
fn crop(image: &Mat, points: &[Point2f; 4]) -> Result<Mat> {
    let width = distance(&points[0], &points[1]).max(distance(&points[2], &points[3])) as i32;
    let height = distance(&points[0], &points[3]).max(distance(&points[1], &points[2])) as i32;
    if width <= 0 || height <= 0 {
        return Err(error("OCR crop dimensions invalid"));
    }
    let target = [
        Point2f::new(0., 0.),
        Point2f::new(width as f32, 0.),
        Point2f::new(width as f32, height as f32),
        Point2f::new(0., height as f32),
    ];
    let transform =
        cv_geometry::get_perspective_transform_slice_def(*points, target).map_err(error)?;
    let mut output = Mat::default();
    opencv::opencv_branch_5! {imgproc::warp_perspective(image,&mut output,&transform,Size::new(width,height),imgproc::INTER_CUBIC,core::BORDER_REPLICATE,Scalar::all(0.0),core::AlgorithmHint::ALGO_HINT_ACCURATE).map_err(error)?;}
    opencv::not_opencv_branch_5! {imgproc::warp_perspective(image,&mut output,&transform,Size::new(width,height),imgproc::INTER_CUBIC,core::BORDER_REPLICATE,Scalar::all(0.0)).map_err(error)?;}
    if f64::from(height) / f64::from(width) >= 1.5 {
        let mut rotated = Mat::default();
        core::rotate(&output, &mut rotated, core::ROTATE_90_COUNTERCLOCKWISE).map_err(error)?;
        output = rotated;
    }
    Ok(output)
}
