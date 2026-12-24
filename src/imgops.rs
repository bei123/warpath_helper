use crate::frame::Gray;
use rustfft::{FftPlanner, num_complex::Complex};

pub fn resize_linear(src: &Gray, width: usize, height: usize) -> Gray {
    if width == src.width && height == src.height {
        return src.clone();
    }
    let mut data = vec![0u8; width * height];
    let scale_x = src.width as f32 / width as f32;
    let scale_y = src.height as f32 / height as f32;
    for y in 0..height {
        let fy = (y as f32 + 0.5) * scale_y - 0.5;
        let y0 = fy.floor() as i32;
        let y1 = y0 + 1;
        let wy = fy - y0 as f32;
        let y0c = y0.clamp(0, src.height as i32 - 1) as usize;
        let y1c = y1.clamp(0, src.height as i32 - 1) as usize;
        for x in 0..width {
            let fx = (x as f32 + 0.5) * scale_x - 0.5;
            let x0 = fx.floor() as i32;
            let x1 = x0 + 1;
            let wx = fx - x0 as f32;
            let x0c = x0.clamp(0, src.width as i32 - 1) as usize;
            let x1c = x1.clamp(0, src.width as i32 - 1) as usize;
            let v00 = src.pixel(x0c, y0c) as f32;
            let v01 = src.pixel(x1c, y0c) as f32;
            let v10 = src.pixel(x0c, y1c) as f32;
            let v11 = src.pixel(x1c, y1c) as f32;
            let v0 = v00 + (v01 - v00) * wx;
            let v1 = v10 + (v11 - v10) * wx;
            data[y * width + x] = (v0 + (v1 - v0) * wy).round().clamp(0.0, 255.0) as u8;
        }
    }
    Gray { width, height, data }
}

pub fn resize_scale(src: &Gray, scale: f32) -> Gray {
    let width = (src.width as f32 * scale).round() as usize;
    let height = (src.height as f32 * scale).round() as usize;
    resize_linear(src, width.max(1), height.max(1))
}

#[derive(Clone, Debug)]
pub struct MatchMap {
    pub width: usize,
    pub height: usize,
    pub scores: Vec<f32>,
}

impl MatchMap {
    pub fn max(&self) -> (f32, usize, usize) {
        let mut best = f32::NEG_INFINITY;
        let mut bx = 0;
        let mut by = 0;
        for y in 0..self.height {
            for x in 0..self.width {
                let s = self.scores[y * self.width + x];
                if s > best {
                    best = s;
                    bx = x;
                    by = y;
                }
            }
        }
        (best, bx, by)
    }
}

fn next_fast(n: usize) -> usize {
    let mut p = 1usize;
    while p < n {
        p <<= 1;
    }
    p
}

fn fft2(planner: &mut FftPlanner<f32>, data: &mut [Complex<f32>], w: usize, h: usize, inverse: bool) {
    let fft_row = if inverse { planner.plan_fft_inverse(w) } else { planner.plan_fft_forward(w) };
    for y in 0..h {
        fft_row.process(&mut data[y * w..(y + 1) * w]);
    }
    let fft_col = if inverse { planner.plan_fft_inverse(h) } else { planner.plan_fft_forward(h) };
    let mut col = vec![Complex::new(0.0, 0.0); h];
    for x in 0..w {
        for y in 0..h {
            col[y] = data[y * w + x];
        }
        fft_col.process(&mut col);
        for y in 0..h {
            data[y * w + x] = col[y];
        }
    }
    if inverse {
        let n = (w * h) as f32;
        for v in data.iter_mut() {
            *v /= n;
        }
    }
}

pub fn match_ccoeff_normed(image: &Gray, templ: &Gray) -> Option<MatchMap> {
    if image.width < templ.width || image.height < templ.height || templ.width == 0 || templ.height == 0 {
        return None;
    }
    let tw = templ.width;
    let th = templ.height;
    let n = (tw * th) as f32;
    let mut t_sum = 0.0f32;
    let mut t_sum2 = 0.0f32;
    for v in &templ.data {
        let f = *v as f32;
        t_sum += f;
        t_sum2 += f * f;
    }
    let t_mean = t_sum / n;
    let t_var = (t_sum2 - t_sum * t_mean).max(0.0);
    let out_w = image.width - tw + 1;
    let out_h = image.height - th + 1;

    let fw = next_fast(image.width + tw - 1);
    let fh = next_fast(image.height + th - 1);
    let mut img_fft = vec![Complex::new(0.0, 0.0); fw * fh];
    let mut tpl_fft = vec![Complex::new(0.0, 0.0); fw * fh];
    for y in 0..image.height {
        for x in 0..image.width {
            img_fft[y * fw + x].re = image.pixel(x, y) as f32;
        }
    }
    for y in 0..th {
        for x in 0..tw {
            tpl_fft[y * fw + x].re = templ.pixel(x, y) as f32 - t_mean;
        }
    }
    let mut planner = FftPlanner::<f32>::new();
    fft2(&mut planner, &mut img_fft, fw, fh, false);
    fft2(&mut planner, &mut tpl_fft, fw, fh, false);
    for i in 0..img_fft.len() {
        img_fft[i] *= tpl_fft[i].conj();
    }
    fft2(&mut planner, &mut img_fft, fw, fh, true);

    let mut integ = vec![0.0f64; (image.width + 1) * (image.height + 1)];
    let mut integ2 = vec![0.0f64; (image.width + 1) * (image.height + 1)];
    let stride = image.width + 1;
    for y in 1..=image.height {
        let mut row = 0.0f64;
        let mut row2 = 0.0f64;
        for x in 1..=image.width {
            let v = image.pixel(x - 1, y - 1) as f64;
            row += v;
            row2 += v * v;
            integ[y * stride + x] = integ[(y - 1) * stride + x] + row;
            integ2[y * stride + x] = integ2[(y - 1) * stride + x] + row2;
        }
    }
    let rect = |table: &[f64], x: usize, y: usize| {
        table[(y + th) * stride + (x + tw)] - table[y * stride + (x + tw)] - table[(y + th) * stride + x]
            + table[y * stride + x]
    };

    let mut scores = vec![0.0f32; out_w * out_h];
    for y in 0..out_h {
        for x in 0..out_w {
            let sum = rect(&integ, x, y);
            let sum2 = rect(&integ2, x, y);
            let i_var = (sum2 - sum * sum / n as f64).max(0.0) as f32;
            let corr = img_fft[y * fw + x].re;
            let denom = (i_var * t_var).sqrt();
            scores[y * out_w + x] = if denom <= 1e-6 { 0.0 } else { (corr / denom).clamp(-1.0, 1.0) };
        }
    }
    Some(MatchMap { width: out_w, height: out_h, scores })
}

pub fn match_best(image: &Gray, templ: &Gray) -> Option<(f32, usize, usize)> {
    match_ccoeff_normed(image, templ).map(|m| m.max())
}

pub fn local_peaks(map: &MatchMap, threshold: f32, radius: usize) -> Vec<(f32, usize, usize)> {
    let mut peaks = Vec::new();
    for y in 0..map.height {
        for x in 0..map.width {
            let s = map.scores[y * map.width + x];
            if s < threshold {
                continue;
            }
            let mut is_max = true;
            let y0 = y.saturating_sub(radius);
            let x0 = x.saturating_sub(radius);
            let y1 = (y + radius + 1).min(map.height);
            let x1 = (x + radius + 1).min(map.width);
            'nb: for yy in y0..y1 {
                for xx in x0..x1 {
                    if map.scores[yy * map.width + xx] > s {
                        is_max = false;
                        break 'nb;
                    }
                }
            }
            if is_max {
                peaks.push((s, x, y));
            }
        }
    }
    peaks.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    peaks
}

pub fn patch_score(a: &Gray, b: &Gray) -> f32 {
    if a.width != b.width || a.height != b.height {
        return 0.0;
    }
    match_best(a, b).map(|v| v.0).unwrap_or(0.0)
}
