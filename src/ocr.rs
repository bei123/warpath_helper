use crate::frame::Bgr;
use crate::paths::{project_root, rec_dict_path, rec_model_path};
use anyhow::{Context, Result, bail};
use ndarray::Array4;
use ort::session::Session;
use ort::value::TensorRef;
use std::sync::{Mutex, OnceLock};

struct Engine {
    session: Session,
    chars: Vec<String>,
}

static ENGINE: OnceLock<Mutex<Engine>> = OnceLock::new();
static INIT_LOCK: Mutex<()> = Mutex::new(());

fn ort_err<T, E: std::fmt::Display>(result: Result<T, E>) -> Result<T> {
    result.map_err(|e| anyhow::anyhow!("{e}"))
}

fn load_engine() -> Result<Engine> {
    let root = project_root();
    let model = rec_model_path(&root);
    let env = ort_err(ort::init().build())?;
    let mut session = ort_err(ort_err(Session::builder(&env))?.with_intra_threads(2))?;
    let mut session = ort_err(session.commit_from_file(&model))
        .with_context(|| format!("load {}", model.display()))?;
    let mut dict_lines = Vec::new();
    if let Ok(meta) = session.metadata() {
        if let Some(text) = meta.custom("character") {
            dict_lines = text.lines().map(|s| s.to_string()).collect();
        }
    }
    if dict_lines.is_empty() {
        let fallback = rec_dict_path(&root);
        let text = std::fs::read_to_string(&fallback)
            .with_context(|| format!("read {}", fallback.display()))?;
        dict_lines = text.lines().map(|s| s.to_string()).collect();
    }
    if dict_lines.is_empty() {
        bail!("OCR dictionary is empty");
    }
    let mut chars = vec![String::new()];
    chars.extend(dict_lines);
    if chars.last().map(String::as_str) != Some(" ") {
        chars.push(" ".into());
    }
    let _ = &mut session;
    Ok(Engine { session, chars })
}

fn engine() -> Result<std::sync::MutexGuard<'static, Engine>> {
    if ENGINE.get().is_none() {
        let _init = INIT_LOCK
            .lock()
            .map_err(|_| anyhow::anyhow!("OCR init lock poisoned"))?;
        if ENGINE.get().is_none() {
            ENGINE
                .set(Mutex::new(load_engine()?))
                .map_err(|_| anyhow::anyhow!("OCR engine already initialized"))?;
        }
    }
    ENGINE
        .get()
        .ok_or_else(|| anyhow::anyhow!("OCR engine missing"))?
        .lock()
        .map_err(|_| anyhow::anyhow!("OCR lock poisoned"))
}

fn resize_rec(crop: &Bgr) -> (usize, Vec<f32>) {
    let height = 48usize;
    let width = ((height as f32) * crop.width as f32 / crop.height.max(1) as f32).round() as usize;
    let width = width.max(1);
    let mut chw = vec![0f32; 3 * height * width];
    let scale_x = crop.width as f32 / width as f32;
    let scale_y = crop.height as f32 / height as f32;
    for y in 0..height {
        let fy = (y as f32 + 0.5) * scale_y - 0.5;
        let y0 = fy.floor() as i32;
        let wy = fy - y0 as f32;
        let y0c = y0.clamp(0, crop.height as i32 - 1) as usize;
        let y1c = (y0 + 1).clamp(0, crop.height as i32 - 1) as usize;
        for x in 0..width {
            let fx = (x as f32 + 0.5) * scale_x - 0.5;
            let x0 = fx.floor() as i32;
            let wx = fx - x0 as f32;
            let x0c = x0.clamp(0, crop.width as i32 - 1) as usize;
            let x1c = (x0 + 1).clamp(0, crop.width as i32 - 1) as usize;
            let p00 = crop.pixel(x0c, y0c);
            let p01 = crop.pixel(x1c, y0c);
            let p10 = crop.pixel(x0c, y1c);
            let p11 = crop.pixel(x1c, y1c);
            for c in 0..3 {
                let v00 = p00[c] as f32;
                let v01 = p01[c] as f32;
                let v10 = p10[c] as f32;
                let v11 = p11[c] as f32;
                let v0 = v00 + (v01 - v00) * wx;
                let v1 = v10 + (v11 - v10) * wx;
                let v = v0 + (v1 - v0) * wy;
                chw[c * height * width + y * width + x] = v / 127.5 - 1.0;
            }
        }
    }
    (width, chw)
}

pub fn warmup() -> Result<()> {
    let _guard = engine()?;
    Ok(())
}

pub fn predict(crop: &Bgr) -> Result<(String, Vec<f32>)> {
    if crop.width == 0 || crop.height == 0 {
        bail!("empty OCR crop");
    }
    let (width, chw) = resize_rec(crop);
    let input = Array4::from_shape_vec((1, 3, 48, width), chw)?;
    let mut guard = engine()?;
    let Engine { session, chars } = &mut *guard;
    let (ids, conf) = {
        let outputs = ort_err(session.run(ort::inputs![ort_err(TensorRef::from_array_view(input.view()))?]))?;
        let array = ort_err(outputs[0].try_extract_array::<f32>())?;
        let shape = array.shape().to_vec();
        if shape.len() != 3 {
            bail!("unexpected OCR output shape {shape:?}");
        }
        let steps = shape[1];
        let scores = array.as_slice().context("non-contiguous OCR scores")?;
        if shape[0] == 0 || shape[2] == 0 {
            bail!("empty OCR output");
        }
        let classes = shape[2];
        let mut ids = Vec::with_capacity(steps);
        let mut conf = Vec::with_capacity(steps);
        for row in scores.chunks_exact(classes).take(steps) {
            let mut best_i = 0usize;
            let mut best_v = f32::NEG_INFINITY;
            for (c, &v) in row.iter().enumerate() {
                if v > best_v {
                    best_v = v;
                    best_i = c;
                }
            }
            ids.push(best_i);
            conf.push(best_v);
        }
        (ids, conf)
    };

    let mut text = String::new();
    let mut kept = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        if *id == 0 {
            continue;
        }
        if i > 0 && ids[i] == ids[i - 1] {
            continue;
        }
        if let Some(ch) = chars.get(*id) {
            text.push_str(ch);
            kept.push((conf[i] * 100.0).round() / 100.0);
        }
    }
    Ok((text, kept))
}
