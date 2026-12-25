use crate::frame::{Bgr, Gray};
use crate::imgops::{MatchMap, local_peaks, match_ccoeff_normed, resize_linear};
use std::time::Instant;

pub const CLASS_NAMES: [&str; 3] = ["高价值", "中价值", "低价值"];
pub const CLASS_POINTS: [i32; 4] = [0, 6, 3, 1];
const SEARCH_WIDTH: usize = 720;
const MAX_TEMPLATE: usize = 280;
const COLOR_GATE: f32 = 0.22;
const CORE_FRAC: f32 = 0.36;

#[derive(Clone)]
pub struct CakeTemplate {
    pub name: String,
    pub priority: usize,
    pub bgr: Bgr,
    pub gray: Gray,
    pub hsv_hist: Vec<f32>,
    pub area: f32,
}

#[derive(Clone, Debug)]
pub struct Target {
    pub x: i32,
    pub y: i32,
    pub vx: f32,
    pub vy: f32,
    pub bbox: (i32, i32, i32, i32),
    pub class_id: usize,
    pub class_name: String,
    pub match_score: f32,
    pub mobile: bool,
}

impl Target {
    pub fn points(&self) -> i32 {
        CLASS_POINTS.get(self.class_id).copied().unwrap_or(0)
    }

    pub fn predicted(&self) -> (i32, i32) {
        self.aim(1.0, 0.08)
    }

    pub fn fall_px_s(&self) -> f32 {
        if self.vy > 40.0 {
            self.vy
        } else {
            default_fall_speed(self.class_id)
        }
    }

    pub fn aim(&self, lead: f32, lag_s: f32) -> (i32, i32) {
        let lag = lag_s.clamp(0.012, 0.48);
        let lead = lead.clamp(0.6, 2.0);
        (self.x, self.y + (self.fall_px_s() * lag * lead).round() as i32)
    }
}

pub fn default_fall_speed(class_id: usize) -> f32 {
    match class_id {
        1 => 530.0,
        2 => 410.0,
        _ => 280.0,
    }
}

#[derive(Clone)]
struct Track {
    x: f32,
    y: f32,
    vy: f32,
    w: i32,
    h: i32,
    class_id: usize,
    match_score: f32,
    misses: i32,
}

pub struct DetectorConfig {
    pub match_threshold: f32,
    #[allow(dead_code)]
    pub lead: f32,
    pub templates: Vec<CakeTemplate>,
}

struct ScaledTemplate {
    priority: usize,
    tw: usize,
    th: usize,
    gray: Gray,
}

pub struct CakeDetector {
    pub region: Region,
    pub config: DetectorConfig,
    prev_gray: Option<Gray>,
    tracks: Vec<Track>,
    tick: u32,
    fall: f32,
    last_at: Option<Instant>,
    last_dt: f32,
    variant_scale: f32,
    variant_fast: bool,
    variants: Vec<ScaledTemplate>,
}

#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl Region {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && y >= self.top && x < self.left + self.width && y < self.top + self.height
    }

    pub fn clamp(&self, x: i32, y: i32) -> (i32, i32) {
        let inset = 6.min(self.width / 2).min(self.height / 2).max(0);
        let left = self.left + inset;
        let top = self.top + inset;
        let right = self.left + self.width - inset - 1;
        let bottom = self.top + self.height - inset - 1;
        (x.clamp(left, right.max(left)), y.clamp(top, bottom.max(top)))
    }
}

pub fn template_too_large(width: usize, height: usize) -> bool {
    width > MAX_TEMPLATE || height > MAX_TEMPLATE
}

pub fn make_template(name: &str, priority: usize, image: Bgr) -> CakeTemplate {
    let core = inset(&image, 0.10);
    let gray = blur5(&core.gray());
    CakeTemplate {
        name: name.to_string(),
        priority,
        hsv_hist: hsv_hist(&core),
        area: (core.width * core.height) as f32,
        bgr: core,
        gray,
    }
}

impl CakeDetector {
    pub fn new(region: Region, config: DetectorConfig) -> Self {
        Self {
            region,
            config,
            prev_gray: None,
            tracks: Vec::new(),
            tick: 0,
            fall: 14.0,
            last_at: None,
            last_dt: 0.05,
            variant_scale: -1.0,
            variant_fast: false,
            variants: Vec::new(),
        }
    }

    pub fn detect(&mut self, frame: &Bgr, fast: bool) -> Vec<Target> {
        let mut templates: Vec<CakeTemplate> = self
            .config
            .templates
            .iter()
            .filter(|item| !template_too_large(item.bgr.width, item.bgr.height))
            .cloned()
            .collect();
        if templates.is_empty() {
            return Vec::new();
        }
        templates.sort_by_key(|item| item.priority);
        let template_refs: Vec<&CakeTemplate> = templates.iter().collect();
        let scale = (SEARCH_WIDTH as f32 / frame.width.max(1) as f32).min(1.0);
        let resized;
        let small = if scale < 0.999 {
            resized = resize_bgr(frame, ((frame.width as f32) * scale).round().max(1.0) as usize, ((frame.height as f32) * scale).round().max(1.0) as usize);
            &resized
        } else {
            frame
        };
        let scale = small.width as f32 / frame.width.max(1) as f32;
        let gray = small.gray();
        self.ensure_variants(&template_refs, scale, fast);
        self.fall = templates
            .iter()
            .map(|item| item.gray.height as f32 * scale * 0.28)
            .fold(8.0, f32::min)
            .max(8.0);
        let now = Instant::now();
        self.last_dt = self
            .last_at
            .map(|prev| now.duration_since(prev).as_secs_f32())
            .unwrap_or(0.05)
            .clamp(0.012, 0.40);
        self.last_at = Some(now);
        self.tick = self.tick.wrapping_add(1);
        let motion = self.motion_mask(&gray);
        let tracked = self.track_local(small, &gray, &template_refs, scale);
        let moving = from_motion(small, &gray, &motion, &template_refs, scale, self.region, self.fall);
        let high: Vec<&CakeTemplate> = template_refs.iter().copied().filter(|item| item.priority == 1).collect();
        let others: Vec<&CakeTemplate> = template_refs.iter().copied().filter(|item| item.priority != 1).collect();
        let threshold = self.config.match_threshold;
        let fall = self.fall;
        let region = self.region;
        let variants = &self.variants;
        let (mut spawning, mut statics) = std::thread::scope(|scope| {
            let high_job = scope.spawn(|| {
                let mut spawning = Vec::new();
                let mut statics = Vec::new();
                if !high.is_empty() {
                    if fast {
                        spawning = from_top(small, &gray, &high, variants, scale, region, threshold, fall);
                    }
                    statics = from_template(small, &gray, &high, variants, scale, region, threshold, fall, fast, false);
                }
                (spawning, statics)
            });
            let other_job = scope.spawn(|| {
                let mut spawning = Vec::new();
                let mut statics = Vec::new();
                if !others.is_empty() {
                    if fast {
                        spawning = from_top(small, &gray, &others, variants, scale, region, threshold, fall);
                    }
                    statics = from_template(small, &gray, &others, variants, scale, region, threshold, fall, fast, true);
                }
                (spawning, statics)
            });
            let edge_job = scope.spawn(|| {
                let mut statics = from_partial(small, &gray, &template_refs, variants, scale, region, threshold, fall, fast);
                statics.extend(from_core(small, &gray, &template_refs, variants, scale, region, threshold, fall));
                statics
            });
            let (mut spawning, mut statics) = high_job.join().expect("high cake scan");
            let (other_spawn, other_static) = other_job.join().expect("mid/low cake scan");
            spawning.extend(other_spawn);
            statics.extend(other_static);
            statics.extend(edge_job.join().expect("edge cake scan"));
            (spawning, statics)
        });
        let mut targets = nms({
            let mut all = moving;
            all.append(&mut spawning);
            all.append(&mut statics);
            for item in tracked {
                if !all.iter().any(|other| other.class_id == item.class_id && same_cake(item.bbox, other.bbox)) {
                    all.push(item);
                }
            }
            all
        });
        targets.retain(|item| {
            let partial = visible_ratio(item, self.region) < 0.86;
            let near_bottom = item.bbox.1 + item.bbox.3 >= self.region.height - 8;
            if item.class_id == 1 {
                if partial && near_bottom {
                    item.match_score >= 0.66
                } else {
                    item.match_score >= if partial { 0.58 } else { 0.62 }
                }
            } else {
                item.match_score >= if partial { 0.54 } else { 0.74 }
            }
        });
        self.update_tracks(&targets);
        targets.retain(|item| visible_ratio(item, self.region) >= 0.08);
        for item in &mut targets {
            if !self.region.contains(item.x, item.y) {
                let (cx, cy) = visible_center(item, self.region);
                item.x = cx;
                item.y = cy;
            }
            let base = default_fall_speed(item.class_id);
            let measured = if item.mobile { item.vy / self.last_dt.max(0.012) } else { 0.0 };
            item.vx = 0.0;
            item.vy = if measured > 80.0 {
                measured.clamp(base * 0.72, base * 1.40)
            } else {
                base
            };
        }
        targets.sort_by(|a, b| a.class_id.cmp(&b.class_id).then(b.match_score.total_cmp(&a.match_score)));
        targets
    }

    fn ensure_variants(&mut self, templates: &[&CakeTemplate], scale: f32, fast: bool) {
        if (self.variant_scale - scale).abs() < 1e-6 && self.variant_fast == fast && !self.variants.is_empty() {
            return;
        }
        self.variants.clear();
        let scales: &[f32] = if fast { &[1.0] } else { &[0.94, 1.0, 1.08] };
        for tmpl in templates {
            let scales: &[f32] = if tmpl.priority == 1 { &[0.94, 1.0, 1.08] } else { scales };
            for rel in scales {
                let tw = ((tmpl.gray.width as f32) * scale * *rel).round().max(12.0) as usize;
                let th = ((tmpl.gray.height as f32) * scale * *rel).round().max(12.0) as usize;
                self.variants.push(ScaledTemplate {
                    priority: tmpl.priority,
                    tw,
                    th,
                    gray: resize_linear(&tmpl.gray, tw, th),
                });
            }
        }
        self.variant_scale = scale;
        self.variant_fast = fast;
    }

    fn motion_mask(&mut self, gray: &Gray) -> Gray {
        let Some(prev) = &self.prev_gray else {
            self.prev_gray = Some(gray.clone());
            return Gray { width: gray.width, height: gray.height, data: vec![0; gray.data.len()] };
        };
        if prev.width != gray.width || prev.height != gray.height {
            self.prev_gray = Some(gray.clone());
            return Gray { width: gray.width, height: gray.height, data: vec![0; gray.data.len()] };
        }
        let mut data = vec![0u8; gray.data.len()];
        for i in 0..data.len() {
            data[i] = if prev.data[i].abs_diff(gray.data[i]) > 14 { 255 } else { 0 };
        }
        self.prev_gray = Some(gray.clone());
        dilate(&Gray { width: gray.width, height: gray.height, data }, 3)
    }

    fn track_local(&mut self, small: &Bgr, gray: &Gray, templates: &[&CakeTemplate], scale: f32) -> Vec<Target> {
        if self.tracks.is_empty() {
            return Vec::new();
        }
        let mut found = Vec::new();
        let mut alive = Vec::new();
        let inv = 1.0 / scale.max(0.001);
        for mut track in self.tracks.drain(..) {
            let Some(tmpl) = templates.iter().find(|item| item.priority == track.class_id) else {
                continue;
            };
            let cx = ((track.x - self.region.left as f32) * scale) as i32;
            let cy = ((track.y + track.vy.max(self.fall) - self.region.top as f32) * scale) as i32;
            let win_w = ((track.w as f32 * scale * 1.15) as i32).max(28);
            let up = ((track.h as f32 * scale * 0.35) as i32).max(10);
            let down = ((track.h as f32 * scale * 1.35 + track.vy.abs() * scale * 1.4) as i32).max(36);
            let x0 = (cx - win_w / 2).max(0) as usize;
            let y0 = (cy - up).max(0) as usize;
            let x1 = ((cx + win_w / 2) as usize).min(gray.width);
            let y1 = ((cy + down) as usize).min(gray.height);
            if x1 < x0 + 16 || y1 < y0 + 16 {
                track.misses += 1;
                if track.misses < 10 {
                    alive.push(track);
                }
                continue;
            }
            let crop = gray.crop(x0, y0, x1 - x0, y1 - y0);
            let crop_bgr = small.crop(x0, y0, x1 - x0, y1 - y0);
            let tw = ((tmpl.gray.width as f32) * scale).round().max(12.0) as usize;
            let th = ((tmpl.gray.height as f32) * scale).round().max(12.0) as usize;
            let pad_x = (tw / 2).max(8);
            let pad_y = (th / 2).max(8);
            let padded = pad_gray(&crop, pad_x, pad_y);
            let templ = resize_linear(&tmpl.gray, tw, th);
            let mut best = -1.0f32;
            let mut best_box = (0i32, 0i32, tw, th);
            if let Some(map) = match_ccoeff_normed(&padded, &templ) {
                let (score, lx, ly) = map.max();
                let ox = lx as i32 - pad_x as i32;
                let oy = ly as i32 - pad_y as i32;
                if let Some(combined) = confirm(&crop_bgr, ox, oy, tw, th, tmpl, score) {
                    best = combined;
                    best_box = (x0 as i32 + ox, y0 as i32 + oy, tw, th);
                }
            }
            if best < 0.52 {
                track.misses += 1;
                let fall = track.vy.max(self.fall);
                track.y += fall;
                if track.y > (self.region.top + self.region.height + track.h) as f32 {
                    continue;
                }
                if track.misses < 8 {
                    alive.push(track);
                }
                continue;
            }
            let (sx, sy, sw, sh) = best_box;
            let bx = (sx as f32 * inv) as i32;
            let by = (sy as f32 * inv) as i32;
            let bw = (sw as f32 * inv) as i32;
            let bh = (sh as f32 * inv) as i32;
            let nx = self.region.left + bx + bw / 2;
            let ny = self.region.top + by + (bh as f32 * 0.7) as i32;
            let vy = (ny as f32 - track.y).max(self.fall * 0.6);
            track.x = 0.2 * track.x + 0.8 * nx as f32;
            track.y = ny as f32;
            track.vy = 0.4 * track.vy + 0.6 * vy;
            track.w = bw;
            track.h = bh;
            track.match_score = best;
            track.misses = 0;
            found.push(make_target(self.region, bx, by, bw, bh, tmpl, best, track.vy, 0.7, true));
            alive.push(track);
        }
        self.tracks = alive;
        found
    }

    fn update_tracks(&mut self, targets: &[Target]) {
        let existing = self.tracks.len();
        let mut used = vec![false; existing];
        for target in targets {
            let mut matched = None;
            for index in 0..existing {
                let track = &self.tracks[index];
                if used[index] || track.class_id != target.class_id {
                    continue;
                }
                let dx = (track.x - target.x as f32).abs();
                let dy = target.y as f32 - track.y;
                if dx < (track.w as f32 * 0.35).max(28.0) && dy >= -40.0 && dy <= (track.h as f32 * 3.5).max(220.0) {
                    matched = Some(index);
                    break;
                }
            }
            if let Some(index) = matched {
                used[index] = true;
                let track = &mut self.tracks[index];
                track.vy = (target.y as f32 - track.y).max(self.fall * 0.6);
                track.x = 0.25 * track.x + 0.75 * target.x as f32;
                track.y = target.y as f32;
                track.w = target.bbox.2;
                track.h = target.bbox.3;
                track.match_score = target.match_score;
                track.misses = 0;
            } else {
                self.tracks.push(Track {
                    x: target.x as f32,
                    y: target.y as f32,
                    vy: target.vy.max(self.fall),
                    w: target.bbox.2,
                    h: target.bbox.3,
                    class_id: target.class_id,
                    match_score: target.match_score,
                    misses: 0,
                });
            }
        }
        if self.tracks.len() > 32 {
            self.tracks.sort_by(|a, b| a.class_id.cmp(&b.class_id).then(b.match_score.total_cmp(&a.match_score)));
            self.tracks.truncate(32);
        }
        let limit = (self.region.top + self.region.height) as f32;
        self.tracks.retain(|track| track.y < limit + track.h as f32);
    }
}

fn from_motion(small: &Bgr, gray: &Gray, motion: &Gray, templates: &[&CakeTemplate], scale: f32, region: Region, fall: f32) -> Vec<Target> {
    if motion.data.iter().all(|v| *v == 0) {
        return Vec::new();
    }
    let min_area = templates.iter().map(|item| item.area * scale * scale * 0.12).fold(60.0, f32::min).max(60.0);
    let max_area = templates.iter().map(|item| item.area * scale * scale * 14.0).fold(0.0, f32::max);
    let blobs = blobs(motion);
    let inv = 1.0 / scale.max(0.001);
    let mut found = Vec::new();
    for (x, y, w, h, area) in blobs.into_iter().take(24) {
        let tall = h as f32 >= w as f32 * 1.15;
        if area < min_area || (area > max_area && !tall) || h > small.height * 85 / 100 {
            continue;
        }
        let x0 = x.saturating_sub(4);
        let y0 = y.saturating_sub(4);
        let x1 = (x + w + 4).min(small.width);
        let y1 = (y + h + 4).min(small.height);
        let split = y0 + (y1 - y0) * 38 / 100;
        if y1 <= split || x1 <= x0 {
            continue;
        }
        let roi = small.crop(x0, split, x1 - x0, y1 - split);
        let Some((tmpl, score)) = classify_roi(&roi, templates) else {
            continue;
        };
        if score < 0.38 {
            continue;
        }
        let Some((sx, sy, tw, th, ncc)) = snap_template(small, gray, x0, y0, x1, y1, tmpl, scale) else {
            continue;
        };
        found.push(make_target(
            region,
            (sx as f32 * inv) as i32,
            (sy as f32 * inv) as i32,
            (tw as f32 * inv) as i32,
            (th as f32 * inv) as i32,
            tmpl,
            (0.55 * ncc + 0.45 * score).max(ncc),
            fall,
            0.65,
            true,
        ));
    }
    found
}

fn snap_template(small: &Bgr, gray: &Gray, x0: usize, y0: usize, x1: usize, y1: usize, tmpl: &CakeTemplate, scale: f32) -> Option<(usize, usize, usize, usize, f32)> {
    let tw = ((tmpl.gray.width as f32) * scale).round().max(12.0) as usize;
    let th = ((tmpl.gray.height as f32) * scale).round().max(12.0) as usize;
    let pad_x = (tw / 3).max(8);
    let pad_y = (th / 3).max(8);
    let sx0 = x0.saturating_sub(pad_x);
    let sy0 = y0.saturating_sub(pad_y);
    let sx1 = (x1 + pad_x).min(gray.width);
    let sy1 = (y1 + pad_y).min(gray.height);
    if sx1 <= sx0 + 8 || sy1 <= sy0 + 8 {
        return None;
    }
    let crop = gray.crop(sx0, sy0, sx1 - sx0, sy1 - sy0);
    let crop_bgr = small.crop(sx0, sy0, sx1 - sx0, sy1 - sy0);
    let templ = resize_linear(&tmpl.gray, tw, th);
    let padded = pad_gray(&crop, tw, th);
    let map = match_ccoeff_normed(&padded, &templ)?;
    let (score, lx, ly) = map.max();
    let ox = lx as i32 - tw as i32;
    let oy = ly as i32 - th as i32;
    let combined = confirm(&crop_bgr, ox, oy, tw, th, tmpl, score)?;
    if combined < 0.52 {
        return None;
    }
    Some(((sx0 as i32 + ox).max(0) as usize, (sy0 as i32 + oy).max(0) as usize, tw, th, combined))
}

fn from_top(small: &Bgr, gray: &Gray, templates: &[&CakeTemplate], variants: &[ScaledTemplate], scale: f32, region: Region, threshold: f32, fall: f32) -> Vec<Target> {
    let band_h = (gray.height * 28 / 100).max(36).min(gray.height);
    let band = gray.crop(0, 0, gray.width, band_h);
    let band_bgr = small.crop(0, 0, small.width, band_h);
    let cut = if templates.first().is_some_and(|item| item.priority == 1) {
        (threshold - 0.06).max(0.54)
    } else {
        (threshold - 0.04).max(0.56)
    };
    scan_templates(&band, &band_bgr, templates, variants, scale, region, cut, fall, 24, true)
}

fn from_template(small: &Bgr, gray: &Gray, templates: &[&CakeTemplate], variants: &[ScaledTemplate], scale: f32, region: Region, threshold: f32, fall: f32, _fast: bool, unit_scale: bool) -> Vec<Target> {
    let cut = if templates.first().is_some_and(|item| item.priority == 1) {
        (threshold - 0.04).max(0.56)
    } else {
        threshold.max(0.58)
    };
    scan_templates(gray, small, templates, variants, scale, region, cut, fall, 40, unit_scale)
}

fn scan_templates(gray: &Gray, color: &Bgr, templates: &[&CakeTemplate], variants: &[ScaledTemplate], scale: f32, region: Region, threshold: f32, fall: f32, limit: usize, unit_scale: bool) -> Vec<Target> {
    let mut found = Vec::new();
    let inv = 1.0 / scale.max(0.001);
    let mut prepared: Vec<&ScaledTemplate> = Vec::new();
    let base_tw: Vec<(usize, usize, usize)> = templates
        .iter()
        .map(|tmpl| {
            (
                tmpl.priority,
                ((tmpl.gray.width as f32) * scale).round().max(12.0) as usize,
                ((tmpl.gray.height as f32) * scale).round().max(12.0) as usize,
            )
        })
        .collect();
    for variant in variants {
        if !templates.iter().any(|item| item.priority == variant.priority) {
            continue;
        }
        if unit_scale {
            let Some((_, tw, th)) = base_tw.iter().find(|item| item.0 == variant.priority) else {
                continue;
            };
            if variant.tw != *tw || variant.th != *th {
                continue;
            }
        }
        if variant.th >= gray.height || variant.tw >= gray.width || variant.tw * variant.th > gray.width * gray.height * 35 / 100 {
            continue;
        }
        prepared.push(variant);
    }
    if prepared.is_empty() {
        return found;
    }
    let maps = match_variants(gray, &prepared);
    for (variant, map) in prepared.iter().zip(maps) {
        let Some(tmpl) = templates.iter().copied().find(|item| item.priority == variant.priority) else {
            continue;
        };
        let Some(map) = map else {
            continue;
        };
        for (score, x, y) in peaks(&map, threshold, (variant.tw.min(variant.th) / 5).max(6), limit) {
            if let Some(combined) = confirm(color, x as i32, y as i32, variant.tw, variant.th, tmpl, score) {
                found.push(make_target(
                    region,
                    (x as f32 * inv) as i32,
                    (y as f32 * inv) as i32,
                    (variant.tw as f32 * inv) as i32,
                    (variant.th as f32 * inv) as i32,
                    tmpl,
                    combined,
                    fall,
                    0.65,
                    false,
                ));
            }
        }
    }
    found
}

fn match_variants(gray: &Gray, variants: &[&ScaledTemplate]) -> Vec<Option<MatchMap>> {
    match_grays(gray, &variants.iter().map(|variant| &variant.gray).collect::<Vec<_>>())
}

fn match_grays(gray: &Gray, templs: &[&Gray]) -> Vec<Option<MatchMap>> {
    if templs.len() <= 1 {
        return templs.iter().map(|templ| match_ccoeff_normed(gray, templ)).collect();
    }
    std::thread::scope(|scope| {
        let handles: Vec<_> = templs.iter().map(|templ| scope.spawn(move || match_ccoeff_normed(gray, templ))).collect();
        handles.into_iter().map(|handle| handle.join().unwrap_or(None)).collect()
    })
}

fn from_partial(small: &Bgr, gray: &Gray, templates: &[&CakeTemplate], variants: &[ScaledTemplate], scale: f32, region: Region, threshold: f32, fall: f32, fast: bool) -> Vec<Target> {
    let max_th = variants.iter().map(|item| item.th).max().unwrap_or(24);
    let band = if fast {
        ((max_th * 2 / 3) + 12).min(gray.height)
    } else {
        (max_th + 10).min(gray.height)
    };
    let mut found = Vec::new();
    if !fast {
        found = scan_partial_band(small, gray, templates, variants, scale, region, threshold, fall, 0, band, 0);
    }
    let bottom = gray.height.saturating_sub(band);
    if bottom > 0 {
        found.extend(scan_partial_band(small, gray, templates, variants, scale, region, threshold, fall, bottom, gray.height - bottom, bottom));
        found.extend(scan_core_band(small, gray, templates, variants, scale, region, fall, bottom, gray.height - bottom));
    }
    found.retain(|item| near_border(item, region));
    found
}

fn near_border(item: &Target, region: Region) -> bool {
    let (x, y, w, h) = item.bbox;
    y <= h || x <= w || y + h >= region.height - h || x + w >= region.width - w
}

fn scan_core_band(small: &Bgr, gray: &Gray, templates: &[&CakeTemplate], variants: &[ScaledTemplate], scale: f32, region: Region, fall: f32, y0: usize, band_h: usize) -> Vec<Target> {
    let mut found = Vec::new();
    if band_h < 12 {
        return found;
    }
    let inv = 1.0 / scale.max(0.001);
    let band = gray.crop(0, y0, gray.width, band_h);
    let mut cores: Vec<(usize, usize, usize, Gray)> = Vec::new();
    let mut max_tw = 12usize;
    let mut max_th = 12usize;
    for tmpl in templates {
        let tw = ((tmpl.gray.width as f32) * scale).round().max(12.0) as usize;
        let th = ((tmpl.gray.height as f32) * scale).round().max(12.0) as usize;
        let core_h = ((th as f32) * CORE_FRAC).round().max(10.0) as usize;
        let Some(variant) = variants.iter().find(|item| item.priority == tmpl.priority && item.tw == tw && item.th == th) else {
            continue;
        };
        let core = variant.gray.crop(0, 0, tw, core_h.min(variant.gray.height));
        max_tw = max_tw.max(core.width);
        max_th = max_th.max(core.height);
        cores.push((tmpl.priority, tw, th, core));
    }
    if cores.is_empty() {
        return found;
    }
    let pad_x = (max_tw / 2).max(8);
    let pad_y = (max_th / 2).max(8);
    let padded = pad_gray(&band, pad_x, pad_y);
    let maps = match_grays(&padded, &cores.iter().map(|item| &item.3).collect::<Vec<_>>());
    for ((priority, tw, th, core), map) in cores.iter().zip(maps) {
        let Some(tmpl) = templates.iter().copied().find(|item| item.priority == *priority) else {
            continue;
        };
        let Some(map) = map else {
            continue;
        };
        for (score, x, y) in peaks(&map, 0.48, (core.width.min(core.height) / 4).max(6), 24) {
            let ox = x as i32 - pad_x as i32;
            let oy = y as i32 - pad_y as i32 + y0 as i32;
            if let Some(combined) = confirm_core_loose(small, ox, oy, *tw, core.height, tmpl, score) {
                found.push(make_target(
                    region,
                    (ox as f32 * inv) as i32,
                    (oy as f32 * inv) as i32,
                    (*tw as f32 * inv) as i32,
                    (*th as f32 * inv) as i32,
                    tmpl,
                    combined,
                    fall,
                    0.65,
                    false,
                ));
            }
        }
    }
    found
}

fn scan_partial_band(small: &Bgr, gray: &Gray, templates: &[&CakeTemplate], variants: &[ScaledTemplate], scale: f32, region: Region, threshold: f32, fall: f32, y0: usize, band_h: usize, y_off: usize) -> Vec<Target> {
    let mut found = Vec::new();
    if band_h < 12 {
        return found;
    }
    let inv = 1.0 / scale.max(0.001);
    let band = gray.crop(0, y0, gray.width, band_h);
    let band_bgr = small.crop(0, y0, small.width, band_h);
    let mut prepared: Vec<&ScaledTemplate> = Vec::new();
    let mut max_tw = 12usize;
    let mut max_th = 12usize;
    let base_tw: Vec<(usize, usize, usize)> = templates
        .iter()
        .map(|tmpl| {
            (
                tmpl.priority,
                ((tmpl.gray.width as f32) * scale).round().max(12.0) as usize,
                ((tmpl.gray.height as f32) * scale).round().max(12.0) as usize,
            )
        })
        .collect();
    for variant in variants {
        let Some((_, tw, th)) = base_tw.iter().find(|item| item.0 == variant.priority) else {
            continue;
        };
        if variant.tw != *tw || variant.th != *th {
            continue;
        }
        max_tw = max_tw.max(variant.tw);
        max_th = max_th.max(variant.th);
        prepared.push(variant);
    }
    if prepared.is_empty() {
        return found;
    }
    let pad_x = (max_tw / 2).max(8);
    let pad_y = (max_th / 2).max(8);
    let padded = pad_gray(&band, pad_x, pad_y);
    let cut = (threshold - 0.04).max(0.54);
    let maps = match_variants(&padded, &prepared);
    for (variant, map) in prepared.iter().zip(maps) {
        let Some(tmpl) = templates.iter().copied().find(|item| item.priority == variant.priority) else {
            continue;
        };
        let Some(map) = map else {
            continue;
        };
        for (score, x, y) in peaks(&map, cut, (variant.tw.min(variant.th) / 5).max(6), 16) {
            let ox = x as i32 - pad_x as i32;
            let oy = y as i32 - pad_y as i32;
            if let Some(combined) = confirm(&band_bgr, ox, oy, variant.tw, variant.th, tmpl, score) {
                if combined < 0.58 {
                    continue;
                }
                if y0 == 0 && combined < 0.64 {
                    continue;
                }
                found.push(make_target(
                    region,
                    (ox as f32 * inv) as i32,
                    ((oy + y_off as i32) as f32 * inv) as i32,
                    (variant.tw as f32 * inv) as i32,
                    (variant.th as f32 * inv) as i32,
                    tmpl,
                    combined,
                    fall,
                    0.65,
                    false,
                ));
            }
        }
    }
    found
}

fn from_core(small: &Bgr, gray: &Gray, templates: &[&CakeTemplate], variants: &[ScaledTemplate], scale: f32, region: Region, _threshold: f32, fall: f32) -> Vec<Target> {
    let mut found = Vec::new();
    let inv = 1.0 / scale.max(0.001);
    let cut = 0.50;
    let mut cores: Vec<(usize, usize, usize, Gray, usize)> = Vec::new();
    let base_tw: Vec<(usize, usize, usize)> = templates
        .iter()
        .map(|tmpl| {
            (
                tmpl.priority,
                ((tmpl.gray.width as f32) * scale).round().max(12.0) as usize,
                ((tmpl.gray.height as f32) * scale).round().max(12.0) as usize,
            )
        })
        .collect();
    for variant in variants {
        let Some((_, tw, th)) = base_tw.iter().find(|item| item.0 == variant.priority) else {
            continue;
        };
        if variant.tw != *tw || variant.th != *th {
            continue;
        }
        let core_h = ((variant.th as f32) * CORE_FRAC).round().max(10.0) as usize;
        if core_h >= variant.th || core_h >= gray.height || variant.tw >= gray.width {
            continue;
        }
        let core = variant.gray.crop(0, 0, variant.tw, core_h);
        cores.push((variant.priority, variant.tw, variant.th, core, core_h));
    }
    if cores.is_empty() {
        return found;
    }
    let maps: Vec<Option<MatchMap>> = if cores.len() <= 1 {
        cores.iter().map(|item| match_ccoeff_normed(gray, &item.3)).collect()
    } else {
        std::thread::scope(|scope| {
            let handles: Vec<_> = cores
                .iter()
                .map(|item| {
                    let core = &item.3;
                    scope.spawn(move || match_ccoeff_normed(gray, core))
                })
                .collect();
            handles.into_iter().map(|handle| handle.join().unwrap_or(None)).collect()
        })
    };
    for ((priority, tw, th, core, core_h), map) in cores.iter().zip(maps) {
        let Some(tmpl) = templates.iter().copied().find(|item| item.priority == *priority) else {
            continue;
        };
        let Some(map) = map else {
            continue;
        };
        for (score, x, y) in peaks(&map, cut, (core.width.min(core.height) / 4).max(6), 28) {
            if let Some(combined) = confirm_core(small, x as i32, y as i32, *tw, *core_h, tmpl, score) {
                found.push(make_target(
                    region,
                    (x as f32 * inv) as i32,
                    (y as f32 * inv) as i32,
                    (*tw as f32 * inv) as i32,
                    (*th as f32 * inv) as i32,
                    tmpl,
                    combined,
                    fall,
                    0.65,
                    false,
                ));
            }
        }
    }
    found
}

fn peaks(map: &MatchMap, threshold: f32, min_dist: usize, limit: usize) -> Vec<(f32, usize, usize)> {
    local_peaks(map, threshold, min_dist).into_iter().take(limit).collect()
}

fn confirm(small: &Bgr, x: i32, y: i32, tw: usize, th: usize, tmpl: &CakeTemplate, ncc: f32) -> Option<f32> {
    if !ncc.is_finite() {
        return None;
    }
    if tmpl.priority == 2 && ncc < 0.70 {
        return None;
    }
    let roi = visible_crop(small, x, y, tw, th)?;
    if roi.gray().stddev() < 10.0 || !looks_like_cake(&roi) || mean_value(&roi) < 58.0 || !class_appearance(&roi, tmpl.priority) {
        return None;
    }
    let visible = (roi.width * roi.height) as f32 / (tw * th).max(1) as f32;
    if visible < 0.10 {
        return None;
    }
    let color = hist_score(&roi, &tmpl.hsv_hist);
    if visible < 0.86 {
        if ncc >= 0.72 && color >= 0.28 {
            return Some(ncc);
        }
        return None;
    }
    if ncc >= 0.72 && color >= 0.24 {
        return Some(ncc);
    }
    if color < COLOR_GATE {
        return None;
    }
    if ncc >= 0.62 {
        return Some(ncc);
    }
    Some(0.74 * ncc + 0.26 * color)
}

fn confirm_core(small: &Bgr, x: i32, y: i32, tw: usize, th: usize, tmpl: &CakeTemplate, ncc: f32) -> Option<f32> {
    if !ncc.is_finite() || ncc < 0.52 {
        return None;
    }
    if tmpl.priority == 2 && ncc < 0.62 {
        return None;
    }
    let roi = visible_crop(small, x, y, tw, th)?;
    if roi.width * roi.height * 4 < tw * th || roi.gray().stddev() < 9.0 || !looks_like_cake(&roi) || mean_value(&roi) < 56.0 || !class_appearance(&roi, tmpl.priority) {
        return None;
    }
    let color = hist_score(&roi, &tmpl.hsv_hist);
    if color < 0.16 {
        return None;
    }
    if ncc >= 0.58 {
        return Some(ncc);
    }
    Some(0.82 * ncc + 0.18 * color)
}

fn confirm_core_loose(small: &Bgr, x: i32, y: i32, tw: usize, th: usize, tmpl: &CakeTemplate, ncc: f32) -> Option<f32> {
    if !ncc.is_finite() || ncc < 0.48 {
        return None;
    }
    if tmpl.priority == 2 && ncc < 0.60 {
        return None;
    }
    let roi = visible_crop(small, x, y, tw, th)?;
    let partial = roi.height + 2 < th || roi.width + 2 < tw;
    let near_bottom = y + th as i32 >= small.height as i32 - 6;
    if roi.gray().stddev() < 8.0 {
        return None;
    }
    if partial && near_bottom && tmpl.priority == 3 {
        if ncc < 0.66 || !has_frosting_or_gold(&roi) {
            return None;
        }
        return Some(ncc);
    }
    if tmpl.priority == 2 && partial && ncc < 0.72 {
        return None;
    }
    if !looks_like_cake(&roi) || mean_value(&roi) < 54.0 || !class_appearance(&roi, tmpl.priority) {
        return None;
    }
    let color = hist_score(&roi, &tmpl.hsv_hist);
    if color < 0.16 {
        return None;
    }
    Some(ncc)
}

fn classify_roi<'a>(roi: &Bgr, templates: &[&'a CakeTemplate]) -> Option<(&'a CakeTemplate, f32)> {
    if roi.width < 8 || roi.height < 8 {
        return None;
    }
    let gray = roi.gray();
    let mut best: Option<(&CakeTemplate, f32)> = None;
    let mut ordered: Vec<(&CakeTemplate, f32)> = templates
        .iter()
        .copied()
        .map(|tmpl| (tmpl, hist_score(roi, &tmpl.hsv_hist)))
        .filter(|item| item.1 >= 0.16)
        .collect();
    ordered.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.priority.cmp(&b.0.priority)));
    let color_cut = ordered.first().map(|item| (item.1 - 0.08).max(0.16)).unwrap_or(1.0);
    for (tmpl, color) in ordered {
        if color < color_cut {
            continue;
        }
        let shape = shape_score(&gray, &tmpl.gray);
        if shape < 0.32 || (tmpl.priority == 1 && shape < 0.40) {
            continue;
        }
        let score = 0.45 * color + 0.55 * shape.max(0.0);
        if score < 0.38 {
            continue;
        }
        if tmpl.priority == 1 && score >= 0.46 {
            return Some((tmpl, score));
        }
        match best {
            None => best = Some((tmpl, score)),
            Some((prev, prev_score)) => {
                if tmpl.priority < prev.priority && score >= prev_score - 0.08 {
                    best = Some((tmpl, score));
                } else if tmpl.priority == prev.priority && score > prev_score {
                    best = Some((tmpl, score));
                } else if tmpl.priority > prev.priority && score > prev_score + 0.10 {
                    best = Some((tmpl, score));
                }
            }
        }
    }
    best
}

fn shape_score(roi: &Gray, templ: &Gray) -> f32 {
    if roi.width < 10 || roi.height < 10 || templ.width < 8 || templ.height < 8 {
        return 0.0;
    }
    let scale = (roi.width as f32 / templ.width as f32).min(roi.height as f32 / templ.height as f32).min(1.6);
    let mut tw = ((templ.width as f32) * scale).round().max(10.0) as usize;
    let mut th = ((templ.height as f32) * scale).round().max(10.0) as usize;
    if tw >= roi.width || th >= roi.height {
        tw = tw.min(roi.width.saturating_sub(1).max(8));
        th = th.min(roi.height.saturating_sub(1).max(8));
    }
    if tw < 8 || th < 8 || tw >= roi.width || th >= roi.height {
        return 0.0;
    }
    match_ccoeff_normed(roi, &resize_linear(templ, tw, th)).map(|map| map.max().0).unwrap_or(0.0)
}

fn nms(mut targets: Vec<Target>) -> Vec<Target> {
    targets.sort_by(|a, b| {
        a.class_id
            .cmp(&b.class_id)
            .then(b.mobile.cmp(&a.mobile))
            .then(b.match_score.total_cmp(&a.match_score))
    });
    let mut kept = Vec::new();
    for target in targets {
        let overlap = kept.iter().any(|other: &Target| other.class_id == target.class_id && same_cake(target.bbox, other.bbox));
        if !overlap {
            kept.push(target);
        }
    }
    kept
}

fn same_cake(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    if iou(a, b) < 0.42 {
        return false;
    }
    let acx = a.0 + a.2 / 2;
    let acy = a.1 + a.3 / 2;
    let bcx = b.0 + b.2 / 2;
    let bcy = b.1 + b.3 / 2;
    let dx = (acx - bcx).abs();
    let dy = (acy - bcy).abs();
    dx * 5 < a.2.min(b.2) * 2 && dy * 5 < a.3.min(b.3) * 2
}

fn iou(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> f32 {
    let (ax, ay, aw, ah) = a;
    let (bx, by, bw, bh) = b;
    let ix = (ax + aw).min(bx + bw) - ax.max(bx);
    let iy = (ay + ah).min(by + bh) - ay.max(by);
    if ix <= 0 || iy <= 0 {
        return 0.0;
    }
    let inter = (ix * iy) as f32;
    let union = (aw * ah + bw * bh) as f32 - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

fn visible_crop(small: &Bgr, x: i32, y: i32, tw: usize, th: usize) -> Option<Bgr> {
    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + tw as i32).clamp(0, small.width as i32) as usize;
    let y1 = (y + th as i32).clamp(0, small.height as i32) as usize;
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return None;
    }
    Some(small.crop(x0, y0, x1 - x0, y1 - y0))
}

fn visible_ratio(item: &Target, region: Region) -> f32 {
    let (x, y, w, h) = item.bbox;
    if w <= 0 || h <= 0 {
        return 0.0;
    }
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(region.width);
    let y1 = (y + h).min(region.height);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    ((x1 - x0) * (y1 - y0)) as f32 / (w * h) as f32
}

fn visible_center(item: &Target, region: Region) -> (i32, i32) {
    let (x, y, w, h) = item.bbox;
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(region.width);
    let y1 = (y + h).min(region.height);
    (region.left + (x0 + x1) / 2, region.top + (y0 + y1) / 2)
}

fn mean_value(roi: &Bgr) -> f32 {
    if roi.width == 0 || roi.height == 0 {
        return 0.0;
    }
    let mut sum = 0u32;
    for y in 0..roi.height {
        for x in 0..roi.width {
            let [b, g, r] = roi.pixel(x, y);
            sum += r.max(g).max(b) as u32;
        }
    }
    sum as f32 / (roi.width * roi.height) as f32
}

fn has_frosting_or_gold(roi: &Bgr) -> bool {
    if roi.width == 0 || roi.height == 0 {
        return false;
    }
    let mut hit = 0u32;
    let total = (roi.width * roi.height) as u32;
    for y in 0..roi.height {
        for x in 0..roi.width {
            let [b, g, r] = roi.pixel(x, y);
            let blue = b > r.saturating_add(8) && b > 78 && b.saturating_add(6) >= g;
            let gold = r > 138 && g > 96 && b < 96 && r > b.saturating_add(40);
            if blue || gold {
                hit += 1;
            }
        }
    }
    hit * 8 >= total
}

fn class_appearance(roi: &Bgr, class_id: usize) -> bool {
    if roi.width == 0 || roi.height == 0 {
        return false;
    }
    let mut green = 0u32;
    let mut cream = 0u32;
    let mut blue = 0u32;
    let mut gold = 0u32;
    let total = (roi.width * roi.height) as u32;
    for y in 0..roi.height {
        for x in 0..roi.width {
            let [b, g, r] = roi.pixel(x, y);
            if g > 52 && g.saturating_add(4) >= r && g > b.saturating_add(4) {
                green += 1;
            }
            if r > 138 && g > 118 && b > 88 && r.saturating_sub(b) < 86 {
                cream += 1;
            }
            if b > r.saturating_add(8) && b > 78 && b.saturating_add(6) >= g {
                blue += 1;
            }
            if r > 138 && g > 96 && b < 96 && r > b.saturating_add(40) {
                gold += 1;
            }
        }
    }
    match class_id {
        1 => green * 22 >= total && blue * 6 < total,
        2 => gold * 28 >= total && cream * 14 >= total,
        3 => blue * 11 >= total || gold * 22 >= total,
        _ => true,
    }
}

fn looks_like_cake(roi: &Bgr) -> bool {
    if roi.width == 0 || roi.height == 0 {
        return false;
    }
    let mut bright = 0u32;
    let mut sat = 0u32;
    let total = (roi.width * roi.height) as u32;
    for y in 0..roi.height {
        for x in 0..roi.width {
            let [b, g, r] = roi.pixel(x, y);
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            if max >= 96 {
                bright += 1;
            }
            if max.saturating_sub(min) >= 28 {
                sat += 1;
            }
        }
    }
    bright * 5 >= total || sat * 6 >= total
}

fn pad_gray(src: &Gray, pad_x: usize, pad_y: usize) -> Gray {
    let width = src.width + pad_x * 2;
    let height = src.height + pad_y * 2;
    let mut data = vec![0u8; width * height];
    for y in 0..height {
        let sy = y.saturating_sub(pad_y).min(src.height.saturating_sub(1));
        for x in 0..width {
            let sx = x.saturating_sub(pad_x).min(src.width.saturating_sub(1));
            data[y * width + x] = src.pixel(sx, sy);
        }
    }
    Gray { width, height, data }
}

fn make_target(region: Region, bx: i32, by: i32, bw: i32, bh: i32, tmpl: &CakeTemplate, score: f32, vy: f32, cy_frac: f32, mobile: bool) -> Target {
    let pad_x = ((bw as f32) * 0.12).round() as i32;
    let pad_y = ((bh as f32) * 0.12).round() as i32;
    Target {
        x: region.left + bx + bw / 2,
        y: region.top + by + (bh as f32 * cy_frac) as i32,
        vx: 0.0,
        vy,
        bbox: (bx - pad_x, by - pad_y, bw + pad_x * 2, bh + pad_y * 2),
        class_id: tmpl.priority,
        class_name: tmpl.name.clone(),
        match_score: score,
        mobile,
    }
}

fn inset(image: &Bgr, frac: f32) -> Bgr {
    let dy = (image.height as f32 * frac) as usize;
    let dx = (image.width as f32 * frac) as usize;
    if image.height < dy * 2 + 12 || image.width < dx * 2 + 12 {
        return image.clone();
    }
    image.crop(dx, dy, image.width - dx * 2, image.height - dy * 2)
}

fn blur5(gray: &Gray) -> Gray {
    let kernel = [1u32, 4, 6, 4, 1];
    let mut tmp = vec![0u8; gray.data.len()];
    for y in 0..gray.height {
        for x in 0..gray.width {
            let mut sum = 0u32;
            let mut weight = 0u32;
            for k in 0..5 {
                let xx = x as i32 + k as i32 - 2;
                if xx >= 0 && (xx as usize) < gray.width {
                    sum += gray.pixel(xx as usize, y) as u32 * kernel[k];
                    weight += kernel[k];
                }
            }
            tmp[y * gray.width + x] = (sum / weight.max(1)) as u8;
        }
    }
    let mut data = vec![0u8; gray.data.len()];
    for y in 0..gray.height {
        for x in 0..gray.width {
            let mut sum = 0u32;
            let mut weight = 0u32;
            for k in 0..5 {
                let yy = y as i32 + k as i32 - 2;
                if yy >= 0 && (yy as usize) < gray.height {
                    sum += tmp[yy as usize * gray.width + x] as u32 * kernel[k];
                    weight += kernel[k];
                }
            }
            data[y * gray.width + x] = (sum / weight.max(1)) as u8;
        }
    }
    Gray { width: gray.width, height: gray.height, data }
}

fn hsv_hist(image: &Bgr) -> Vec<f32> {
    let mut hist = vec![0.0f32; 18 * 16];
    for y in 0..image.height {
        for x in 0..image.width {
            let [b, g, r] = image.pixel(x, y);
            let (h, s, _) = bgr_hsv(b, g, r);
            let hi = (h as usize * 18 / 180).min(17);
            let si = (s as usize * 16 / 256).min(15);
            hist[hi * 16 + si] += 1.0;
        }
    }
    let norm = hist.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    for value in &mut hist {
        *value /= norm;
    }
    hist
}

fn hist_score(image: &Bgr, hist: &[f32]) -> f32 {
    let other = hsv_hist(image);
    other.iter().zip(hist.iter()).map(|(a, b)| a * b).sum::<f32>().clamp(0.0, 1.0)
}

fn bgr_hsv(b: u8, g: u8, r: u8) -> (u8, u8, u8) {
    let r = r as f32;
    let g = g as f32;
    let b = b as f32;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let mut h = if delta < 1e-3 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let s = if max <= 1e-3 { 0.0 } else { delta / max };
    ((h / 2.0).round() as u8, (s * 255.0).round() as u8, max.round() as u8)
}

fn dilate(mask: &Gray, radius: usize) -> Gray {
    let mut horiz = vec![0u8; mask.data.len()];
    for y in 0..mask.height {
        for x in 0..mask.width {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius + 1).min(mask.width);
            let mut on = false;
            for xx in x0..x1 {
                if mask.data[y * mask.width + xx] > 0 {
                    on = true;
                    break;
                }
            }
            horiz[y * mask.width + x] = if on { 255 } else { 0 };
        }
    }
    let mut data = vec![0u8; mask.data.len()];
    for y in 0..mask.height {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius + 1).min(mask.height);
        for x in 0..mask.width {
            let mut on = false;
            for yy in y0..y1 {
                if horiz[yy * mask.width + x] > 0 {
                    on = true;
                    break;
                }
            }
            data[y * mask.width + x] = if on { 255 } else { 0 };
        }
    }
    Gray { width: mask.width, height: mask.height, data }
}

fn blobs(mask: &Gray) -> Vec<(usize, usize, usize, usize, f32)> {
    let mut seen = vec![false; mask.data.len()];
    let mut out = Vec::new();
    for y in 0..mask.height {
        for x in 0..mask.width {
            let start = y * mask.width + x;
            if seen[start] || mask.data[start] == 0 {
                continue;
            }
            let mut stack = vec![(x, y)];
            seen[start] = true;
            let mut min_x = x;
            let mut min_y = y;
            let mut max_x = x;
            let mut max_y = y;
            let mut area = 0.0f32;
            while let Some((cx, cy)) = stack.pop() {
                area += 1.0;
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);
                for (nx, ny) in [(cx.wrapping_sub(1), cy), (cx + 1, cy), (cx, cy.wrapping_sub(1)), (cx, cy + 1)] {
                    if nx >= mask.width || ny >= mask.height {
                        continue;
                    }
                    let idx = ny * mask.width + nx;
                    if !seen[idx] && mask.data[idx] > 0 {
                        seen[idx] = true;
                        stack.push((nx, ny));
                    }
                }
            }
            out.push((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1, area));
        }
    }
    out.sort_by(|a, b| b.4.total_cmp(&a.4));
    out
}

pub fn resize_bgr(src: &Bgr, width: usize, height: usize) -> Bgr {
    if width == src.width && height == src.height {
        return src.clone();
    }
    let mut data = vec![0u8; width * height * 3];
    if width <= src.width && height <= src.height {
        for y in 0..height {
            let y0 = y * src.height / height;
            let y1 = ((y + 1) * src.height / height).max(y0 + 1).min(src.height);
            for x in 0..width {
                let x0 = x * src.width / width;
                let x1 = ((x + 1) * src.width / width).max(x0 + 1).min(src.width);
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                let ys = if y1 - y0 > 2 { [y0, (y0 + y1) / 2] } else { [y0, y0] };
                let xs = if x1 - x0 > 2 { [x0, (x0 + x1) / 2] } else { [x0, x0] };
                for yy in ys {
                    if yy >= y1 {
                        continue;
                    }
                    for xx in xs {
                        if xx >= x1 {
                            continue;
                        }
                        let p = src.pixel(xx, yy);
                        sum[0] += p[0] as u32;
                        sum[1] += p[1] as u32;
                        sum[2] += p[2] as u32;
                        count += 1;
                    }
                }
                let i = (y * width + x) * 3;
                data[i] = (sum[0] / count.max(1)) as u8;
                data[i + 1] = (sum[1] / count.max(1)) as u8;
                data[i + 2] = (sum[2] / count.max(1)) as u8;
            }
        }
        return Bgr { width, height, data };
    }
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
            let p00 = src.pixel(x0c, y0c);
            let p01 = src.pixel(x1c, y0c);
            let p10 = src.pixel(x0c, y1c);
            let p11 = src.pixel(x1c, y1c);
            let i = (y * width + x) * 3;
            for c in 0..3 {
                let v0 = p00[c] as f32 + (p01[c] as f32 - p00[c] as f32) * wx;
                let v1 = p10[c] as f32 + (p11[c] as f32 - p10[c] as f32) * wx;
                data[i + c] = (v0 + (v1 - v0) * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Bgr { width, height, data }
}
