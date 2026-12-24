use crate::frame::{Bgr, Gray};
use crate::imgops::match_best;
use crate::ocr::predict;
use crate::paths::{project_root, sample_path};
use crate::frame::load_bgr;
use anyhow::Result;
use regex::Regex;
use std::sync::OnceLock;

fn helmet() -> &'static Gray {
    static HELMET: OnceLock<Gray> = OnceLock::new();
    HELMET.get_or_init(|| {
        let root = project_root();
        let img = load_bgr(&sample_path(&root, "image(3).webp")).expect("image(3)");
        img.gray().crop(1569, 52, 30, 30)
    })
}

pub fn parse(text: &str) -> Option<(i32, i32)> {
    let comma = Regex::new(r"^[1-9][,，][0-9]{3}$").unwrap();
    let wan = Regex::new(r"^[1-9]\d?\.\d{2}万$").unwrap();
    let plain = Regex::new(r"^(?:0|[1-9]\d{0,3})$").unwrap();
    if comma.is_match(text) {
        let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
        return Some((digits.parse().ok()?, 0));
    }
    if wan.is_match(text) {
        let body = text.trim_end_matches('万').replace('.', "");
        return Some((body.parse::<i32>().ok()? * 100, 100));
    }
    if plain.is_match(text) {
        return Some((text.parse().ok()?, 0));
    }
    None
}

pub fn read(frame: &Bgr) -> Result<Option<(i32, i32)>> {
    let w = frame.width;
    if frame.height < 145 || w < 555 {
        return Ok(None);
    }
    let roi = frame.crop_i((w as i32) - 555, 0, (w as i32) - 145, 145);
    if roi.height < 33 || roi.width < 120 {
        return Ok(None);
    }
    let gray = roi.gray();
    let Some((score, x, y)) = match_best(&gray, helmet()) else {
        return Ok(None);
    };
    if score < 0.83 || y < 1 || y + 32 > roi.height || x + 116 > roi.width {
        return Ok(None);
    }
    let x = x + 33;
    let strip = roi.crop(x, y.saturating_sub(1), 83.min(roi.width.saturating_sub(x)), 33);
    let mut light = Gray {
        width: strip.width,
        height: strip.height,
        data: vec![0; strip.width * strip.height],
    };
    for i in 0..light.data.len() {
        let p = [strip.data[i * 3], strip.data[i * 3 + 1], strip.data[i * 3 + 2]];
        light.data[i] = p[0].min(p[1]).min(p[2]);
    }
    let mut cols = Vec::new();
    for col in 0..light.width {
        let mut count = 0;
        for row in 0..light.height {
            if light.pixel(col, row) > 155 {
                count += 1;
            }
        }
        if count >= 2 {
            cols.push(col);
        }
    }
    if cols.is_empty() || *cols.last().unwrap() >= 81 {
        return Ok(None);
    }
    let left = cols[0].saturating_sub(1);
    let right = (cols.last().unwrap() + 2).min(light.width);
    let crop = light.crop(left, 0, right - left, light.height);

    let mut variants = Vec::new();
    for offset in [0i32, -3, 2] {
        let sx = x as i32 + offset;
        if sx >= 0 {
            variants.push(roi.crop_i(sx, y as i32 - 1, sx + 83, y as i32 + 32));
        }
    }
    for pad in [4usize, 9] {
        let mut padded = Bgr::zeros(crop.width + pad * 2, crop.height + 4);
        for i in 0..padded.data.len() / 3 {
            padded.data[i * 3] = 30;
            padded.data[i * 3 + 1] = 30;
            padded.data[i * 3 + 2] = 30;
        }
        for row in 0..crop.height {
            for col in 0..crop.width {
                let inv = 255 - crop.pixel(col, row);
                let i = ((row + 2) * padded.width + col + pad) * 3;
                padded.data[i] = inv;
                padded.data[i + 1] = inv;
                padded.data[i + 2] = inv;
            }
        }
        variants.push(padded);
    }

    let mut values = Vec::new();
    let mut reliable = false;
    for variant in variants {
        if variant.width == 0 || variant.height == 0 {
            continue;
        }
        let (text, conf) = predict(&variant)?;
        if let Some(value) = parse(&text) {
            values.push(value);
            reliable |= text.chars().zip(conf.iter()).all(|(c, p)| !c.is_ascii_digit() || *p >= 0.80);
        }
    }
    if reliable && values.len() >= 2 && values.iter().all(|v| *v == values[0]) {
        return Ok(Some(values[0]));
    }
    Ok(None)
}
