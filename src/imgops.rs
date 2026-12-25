use crate::frame::Gray;
use rustfft::{FftPlanner, num_complex::Complex};
use std::cell::RefCell;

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

fn template_stamp(templ: &Gray) -> u64 {
    let mut stamp = (templ.width as u64) << 32 | templ.height as u64;
    if templ.data.is_empty() {
        return stamp;
    }
    stamp ^= templ.data[0] as u64;
    stamp ^= (templ.data[templ.data.len() / 2] as u64) << 8;
    stamp ^= (templ.data[templ.data.len() - 1] as u64) << 16;
    stamp ^= (templ.data.iter().map(|v| *v as u64).sum::<u64>()) << 24;
    stamp
}

fn next_fast(n: usize) -> usize {
    let mut p = 1usize;
    while p < n {
        p <<= 1;
    }
    p
}

fn transpose_copy(src: &[Complex<f32>], w: usize, h: usize, dst: &mut [Complex<f32>]) {
    const BLOCK: usize = 16;
    let mut y0 = 0;
    while y0 < h {
        let y1 = (y0 + BLOCK).min(h);
        let mut x0 = 0;
        while x0 < w {
            let x1 = (x0 + BLOCK).min(w);
            for y in y0..y1 {
                for x in x0..x1 {
                    dst[x * h + y] = src[y * w + x];
                }
            }
            x0 += BLOCK;
        }
        y0 += BLOCK;
    }
}

fn fft2(planner: &mut FftPlanner<f32>, data: &mut [Complex<f32>], w: usize, h: usize, inverse: bool, scratch: &mut [Complex<f32>]) {
    let fft_row = if inverse { planner.plan_fft_inverse(w) } else { planner.plan_fft_forward(w) };
    for y in 0..h {
        fft_row.process(&mut data[y * w..(y + 1) * w]);
    }
    transpose_copy(data, w, h, scratch);
    let fft_col = if inverse { planner.plan_fft_inverse(h) } else { planner.plan_fft_forward(h) };
    for x in 0..w {
        fft_col.process(&mut scratch[x * h..(x + 1) * h]);
    }
    transpose_copy(scratch, h, w, data);
    if inverse {
        let n = (w * h) as f32;
        for v in data.iter_mut() {
            *v /= n;
        }
    }
}

pub struct NccMatcher {
    planner: FftPlanner<f32>,
    img_fft: Vec<Complex<f32>>,
    tpl_fft: Vec<Complex<f32>>,
    work: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    integ: Vec<f64>,
    integ2: Vec<f64>,
    fw: usize,
    fh: usize,
    image_w: usize,
    image_h: usize,
    prepared: bool,
    tpl_fw: usize,
    tpl_fh: usize,
    tpl_w: usize,
    tpl_h: usize,
    tpl_stamp: u64,
    tpl_ready: bool,
}

impl NccMatcher {
    pub fn new() -> Self {
        Self {
            planner: FftPlanner::new(),
            img_fft: Vec::new(),
            tpl_fft: Vec::new(),
            work: Vec::new(),
            scratch: Vec::new(),
            integ: Vec::new(),
            integ2: Vec::new(),
            fw: 0,
            fh: 0,
            image_w: 0,
            image_h: 0,
            prepared: false,
            tpl_fw: 0,
            tpl_fh: 0,
            tpl_w: 0,
            tpl_h: 0,
            tpl_stamp: 0,
            tpl_ready: false,
        }
    }

    pub fn prepare(&mut self, image: &Gray, max_tw: usize, max_th: usize) {
        let fw = next_fast(image.width + max_tw.max(1) - 1);
        let fh = next_fast(image.height + max_th.max(1) - 1);
        let fft_len = fw * fh;
        if self.img_fft.len() != fft_len {
            self.img_fft.resize(fft_len, Complex::new(0.0, 0.0));
            self.tpl_fft.resize(fft_len, Complex::new(0.0, 0.0));
            self.work.resize(fft_len, Complex::new(0.0, 0.0));
        }
        self.img_fft.fill(Complex::new(0.0, 0.0));
        self.tpl_fft.fill(Complex::new(0.0, 0.0));
        self.work.fill(Complex::new(0.0, 0.0));
        if self.scratch.len() < fft_len {
            self.scratch.resize(fft_len, Complex::new(0.0, 0.0));
        }
        for y in 0..image.height {
            for x in 0..image.width {
                self.img_fft[y * fw + x].re = image.pixel(x, y) as f32;
            }
        }
        fft2(&mut self.planner, &mut self.img_fft, fw, fh, false, &mut self.scratch);
        self.tpl_ready = false;
        let stride = image.width + 1;
        let integ_len = stride * (image.height + 1);
        self.integ.resize(integ_len, 0.0);
        self.integ2.resize(integ_len, 0.0);
        self.integ.fill(0.0);
        self.integ2.fill(0.0);
        for y in 1..=image.height {
            let mut row = 0.0f64;
            let mut row2 = 0.0f64;
            for x in 1..=image.width {
                let v = image.pixel(x - 1, y - 1) as f64;
                row += v;
                row2 += v * v;
                self.integ[y * stride + x] = self.integ[(y - 1) * stride + x] + row;
                self.integ2[y * stride + x] = self.integ2[(y - 1) * stride + x] + row2;
            }
        }
        self.fw = fw;
        self.fh = fh;
        self.image_w = image.width;
        self.image_h = image.height;
        self.prepared = true;
    }

    pub fn match_prepared(&mut self, templ: &Gray) -> Option<MatchMap> {
        if !self.prepared || self.image_w < templ.width || self.image_h < templ.height || templ.width == 0 || templ.height == 0 {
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
        let out_w = self.image_w - tw + 1;
        let out_h = self.image_h - th + 1;
        let stamp = template_stamp(templ);
        if !(self.tpl_ready && self.tpl_fw == self.fw && self.tpl_fh == self.fh && self.tpl_w == tw && self.tpl_h == th && self.tpl_stamp == stamp) {
            self.tpl_fft.fill(Complex::new(0.0, 0.0));
            for y in 0..th {
                for x in 0..tw {
                    self.tpl_fft[y * self.fw + x].re = templ.pixel(x, y) as f32 - t_mean;
                }
            }
            fft2(&mut self.planner, &mut self.tpl_fft, self.fw, self.fh, false, &mut self.scratch);
            self.tpl_fw = self.fw;
            self.tpl_fh = self.fh;
            self.tpl_w = tw;
            self.tpl_h = th;
            self.tpl_stamp = stamp;
            self.tpl_ready = true;
        }
        self.work.copy_from_slice(&self.img_fft);
        for i in 0..self.work.len() {
            self.work[i] *= self.tpl_fft[i].conj();
        }
        fft2(&mut self.planner, &mut self.work, self.fw, self.fh, true, &mut self.scratch);
        let stride = self.image_w + 1;
        let mut scores = vec![0.0f32; out_w * out_h];
        for y in 0..out_h {
            for x in 0..out_w {
                let sum = self.integ[(y + th) * stride + (x + tw)] - self.integ[y * stride + (x + tw)]
                    - self.integ[(y + th) * stride + x]
                    + self.integ[y * stride + x];
                let sum2 = self.integ2[(y + th) * stride + (x + tw)] - self.integ2[y * stride + (x + tw)]
                    - self.integ2[(y + th) * stride + x]
                    + self.integ2[y * stride + x];
                let i_var = (sum2 - sum * sum / n as f64).max(0.0) as f32;
                let corr = self.work[y * self.fw + x].re;
                let denom = (i_var * t_var).sqrt();
                let raw = if denom <= 1e-6 { 0.0 } else { corr / denom };
                scores[y * out_w + x] = if raw.is_finite() { raw.clamp(-1.0, 1.0) } else { 0.0 };
            }
        }
        Some(MatchMap { width: out_w, height: out_h, scores })
    }

    pub fn match_once(&mut self, image: &Gray, templ: &Gray) -> Option<MatchMap> {
        if image.width < templ.width || image.height < templ.height || templ.width == 0 || templ.height == 0 {
            return None;
        }
        self.prepare(image, templ.width, templ.height);
        self.match_prepared(templ)
    }
}

thread_local! {
    static MATCHER: RefCell<NccMatcher> = RefCell::new(NccMatcher::new());
}

pub fn match_ccoeff_normed(image: &Gray, templ: &Gray) -> Option<MatchMap> {
    MATCHER.with(|matcher| matcher.borrow_mut().match_once(image, templ))
}

pub fn with_matcher<R>(f: impl FnOnce(&mut NccMatcher) -> R) -> R {
    MATCHER.with(|matcher| f(&mut matcher.borrow_mut()))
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
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
    peaks
}

pub fn patch_score(a: &Gray, b: &Gray) -> f32 {
    if a.width != b.width || a.height != b.height {
        return 0.0;
    }
    match_best(a, b).map(|v| v.0).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Gray;

    fn gray(width: usize, height: usize, fill: impl Fn(usize, usize) -> u8) -> Gray {
        let mut data = vec![0u8; width * height];
        for y in 0..height {
            for x in 0..width {
                data[y * width + x] = fill(x, y);
            }
        }
        Gray { width, height, data }
    }

    #[test]
    fn ncc_reuse_survives_size_change() {
        let large = gray(180, 120, |x, y| ((x * 13 + y * 7) % 251) as u8);
        let small = gray(70, 60, |x, y| ((x * 9 + y * 11) % 241) as u8);
        let templ = gray(24, 20, |x, y| ((x * 5 + y * 3) % 239) as u8);
        let first = match_ccoeff_normed(&small, &templ).unwrap().max().0;
        let _ = match_ccoeff_normed(&large, &templ).unwrap();
        let second = match_ccoeff_normed(&small, &templ).unwrap().max().0;
        assert!(first.is_finite() && second.is_finite());
        assert!((first - second).abs() < 1e-4, "first={first} second={second}");
        assert!(second < 0.99, "reused matcher inflated score to {second}");
    }
}
