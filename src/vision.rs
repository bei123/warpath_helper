use crate::frame::{Bgr, Gray, decode_gray, load_bgr};
use crate::imgops::{local_peaks, match_best, match_ccoeff_normed, patch_score, resize_linear, resize_scale};
use crate::ocr::predict;
use crate::paths::{project_root, sample_path};
use anyhow::{Context, Result};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub scores: HashMap<String, f32>,
    pub notes: HashMap<String, String>,
}

impl Stats {
    pub fn set(&mut self, key: &str, value: f32) {
        self.scores.insert(key.to_string(), (value * 1000.0).round() / 1000.0);
    }
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub points: HashMap<String, (i32, i32)>,
    pub coords: Option<String>,
}

impl State {
    pub fn get(&self, key: &str) -> Option<(i32, i32)> {
        self.points.get(key).copied()
    }
    pub fn set(&mut self, key: &str, pos: (i32, i32)) {
        self.points.insert(key.to_string(), pos);
    }
    pub fn has(&self, key: &str) -> bool {
        self.points.contains_key(key)
    }
}

pub struct Templates {
    pub gray: HashMap<String, Gray>,
    pub levels: Vec<(f32, Gray)>,
}

pub struct Vision {
    pub templates: Templates,
    pub target: Option<String>,
    pub pin: Option<String>,
    pub learned: PathBuf,
    pub labels: Vec<Gray>,
}

fn load_sample(i: u32) -> Result<Bgr> {
    let path = sample_path(&project_root(), &format!("image({i}).webp"));
    load_bgr(&path).with_context(|| format!("无法读取样例图 {}", path.display()))
}

impl Vision {
    pub fn load() -> Result<Self> {
        let menu = load_sample(2)?;
        let world = load_sample(3)?;
        let panel = load_sample(4)?;
        let mut gray = HashMap::new();
        let put = |map: &mut HashMap<String, Gray>, key: &str, img: &Bgr, y: usize, x: usize, h: usize, w: usize| {
            map.insert(key.to_string(), img.crop(x, y, w, h).gray());
        };
        put(&mut gray, "navy", &panel, 56, 1648, 38, 62);
        put(&mut gray, "close", &panel, 54, 1841, 40, 40);
        put(&mut gray, "full", &panel, 256, 1777, 24, 83);
        put(&mut gray, "empty", &panel, 393, 1729, 25, 132);
        put(&mut gray, "train", &panel, 450, 1741, 47, 95);
        put(&mut gray, "open", &world, 1075, 1812, 22, 48);
        put(&mut gray, "formation_icon", &world, 1046, 1816, 28, 40);
        put(&mut gray, "select", &world, 873, 1537, 33, 34);
        put(&mut gray, "anchor", &world, 868, 1728, 38, 40);
        put(&mut gray, "selected", &menu, 873, 1533, 37, 37);
        put(&mut gray, "coords", &menu, 422, 540, 21, 123);
        put(&mut gray, "commander", &menu, 448, 485, 26, 74);
        put(&mut gray, "name", &menu, 449, 749, 24, 101);
        put(&mut gray, "attack", &menu, 650, 1195, 51, 54);
        gray.insert("base_menu".into(), menu.crop(1041, 592, 254, 36).red_channel());
        gray.insert("base".into(), world.crop(1150, 546, 254, 36).red_channel());
        let current_map = load_sample(5)?.gray();
        gray.insert("white_current".into(), current_map.crop(1023, 401, 244, 34));
        let level34 = current_map.crop(1130, 453, 29, 23);
        gray.insert("level34".into(), level34.clone());
        let white = decode_gray(&std::fs::read(sample_path(&project_root(), "white.webp"))?)?
            .crop(1142, 173, 236, 32);
        gray.insert("white".into(), white.clone());
        for scale in [0.94f32, 1.06, 1.10, 0.88] {
            gray.insert(format!("white_{scale}"), resize_scale(&white, scale));
        }
        let levels = [1.0f32, 1.1, 0.9, 1.2]
            .into_iter()
            .map(|scale| (scale, resize_scale(&level34, scale)))
            .collect();
        let mut vision = Self {
            templates: Templates { gray, levels },
            target: None,
            pin: None,
            learned: project_root().join("learned").join("48764_56605"),
            labels: Vec::new(),
        };
        vision.labels = vision.read_labels();
        Ok(vision)
    }

    pub fn configure_target(&mut self, nickname: &str) -> Result<()> {
        let nickname = nickname.trim();
        if nickname.is_empty() {
            anyhow::bail!("昵称不能为空");
        }
        self.target = Some(nickname.to_string());
        let digest = Sha256::digest(nickname.as_bytes());
        let hex = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
        self.learned = project_root().join("learned").join(&hex[..24]);
        self.labels = self.read_labels();
        let path = self.learned.join("coords.txt");
        self.pin = if path.exists() {
            Some(std::fs::read_to_string(path)?.trim().to_string())
        } else {
            None
        };
        crate::logln!(
            "指定指挥官 {} 绑定坐标 {}",
            nickname,
            self.pin.clone().unwrap_or_else(|| "首次核对后绑定".into())
        );
        Ok(())
    }

    fn read_labels(&self) -> Vec<Gray> {
        let mut labels = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.learned) else {
            return labels;
        };
        let mut paths: Vec<_> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        paths.sort();
        paths.reverse();
        for path in paths {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !name.starts_with("label_") || !name.ends_with(".png") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(tpl) = decode_gray(&bytes) {
                    if tpl.width == 236 && tpl.height == 36 {
                        labels.push(tpl);
                    }
                }
            }
        }
        labels
    }

    pub fn find(
        &self,
        im: &Gray,
        key: &str,
        box_: Option<(i32, i32, i32, i32)>,
        threshold: f32,
        stats: Option<&mut Stats>,
        template: Option<&Gray>,
    ) -> Option<(i32, i32)> {
        let h = im.height as i32;
        let w = im.width as i32;
        let (x, y, r, b) = box_.unwrap_or((0, 0, w, h));
        let x = x.max(0);
        let y = y.max(0);
        let roi = im.crop_i(x, y, r, b);
        let tpl = template.unwrap_or_else(|| self.templates.gray.get(key).expect(key));
        if roi.height < tpl.height || roi.width < tpl.width {
            return None;
        }
        let (score, i, j) = match_best(&roi, tpl)?;
        if let Some(stats) = stats {
            stats.set(key, score);
        }
        if score >= threshold {
            Some((x + i as i32 + tpl.width as i32 / 2, y + j as i32 + tpl.height as i32 / 2))
        } else {
            None
        }
    }

    fn white_candidates(&self, im: &Gray, stats: &mut Stats) -> Vec<(String, (i32, i32), Gray)> {
        let mut seeds = Vec::new();
        let mut ready = Vec::new();
        let mut keys: Vec<_> = self.templates.gray.keys().filter(|k| k.starts_with("white")).cloned().collect();
        keys.sort();
        for key in keys {
            if let Some(point) = self.find(im, &key, None, 0.4, Some(stats), None) {
                if stats.scores.get(&key).copied().unwrap_or(0.0) >= 0.74 {
                    ready.push((key.clone(), point, self.templates.gray[&key].clone()));
                }
                seeds.push((
                    stats.scores.get(&key).copied().unwrap_or(0.0),
                    point,
                    self.templates.gray[&key].width,
                ));
            }
        }
        seeds.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        let mut best = 0.0f32;
        let mut candidate = None;
        let white = &self.templates.gray["white"];
        for (_, (x, y), width) in seeds.into_iter().take(2) {
            for tw in (width as i32 - 10)..=(width as i32 + 10) {
                if tw <= 0 {
                    continue;
                }
                let th = ((tw as f32) * 32.0 / 236.0).round() as usize;
                let tpl = resize_linear(white, tw as usize, th.max(1));
                let mut local = Stats::default();
                let point = self.find(
                    im,
                    "fine",
                    Some((x - 165, y - 40, x + 165, y + 40)),
                    0.74,
                    Some(&mut local),
                    Some(&tpl),
                );
                let score = local.scores.get("fine").copied().unwrap_or(0.0);
                if score > best {
                    best = score;
                    stats.set("fine", score);
                    stats.notes.insert("fine_width".into(), tw.to_string());
                    if let Some(point) = point {
                        candidate = Some(("fine".into(), point, tpl));
                    }
                }
            }
        }
        if let Some(candidate) = candidate {
            ready.push(candidate);
        }
        ready
    }

    fn selection(&self, color: &Bgr, im: &Gray, stats: &mut Stats) -> State {
        let h = im.height as i32;
        let w = im.width as i32;
        let Some(anchor) = self.find(im, "anchor", Some((w - 255, h - 285, w - 70, h - 155)), 0.82, Some(stats), None) else {
            return State::default();
        };
        let x = anchor.0 - 194;
        let y = anchor.1 + 1;
        let box_ = (x - 32, y - 32, x + 32, y + 32);
        let tick = self.find(im, "selected", Some(box_), 0.82, Some(stats), None)
            .or_else(|| self.find(im, "select", Some(box_), 0.82, Some(stats), None));
        let region = color.crop_i(x - 310, y - 20, x + 110, y + 55);
        let mut gold = vec![false; region.width * region.height];
        for i in 0..gold.len() {
            let b = region.data[i * 3] as i16;
            let g = region.data[i * 3 + 1] as i16;
            let r = region.data[i * 3 + 2] as i16;
            gold[i] = r > 185 && g > 155 && r - b > 42;
        }
        let mut button_sum = 0.0;
        let mut button_n = 0.0;
        for row in 0..40.min(region.height) {
            for col in 282..338.min(region.width) {
                button_n += 1.0;
                if gold[row * region.width + col] {
                    button_sum += 1.0;
                }
            }
        }
        let button = if button_n == 0.0 { 0.0 } else { button_sum / button_n };
        let mut borders = Vec::new();
        for k in [10usize, 230] {
            let mut best: f32 = 0.0;
            for row in 49..74.min(region.height) {
                let mut row_sum = 0.0;
                let mut row_n = 0.0;
                for col in k..(k + 150).min(region.width) {
                    row_n += 1.0;
                    if gold[row * region.width + col] {
                        row_sum += 1.0;
                    }
                }
                if row_n > 0.0 {
                    best = best.max(row_sum / row_n);
                }
            }
            borders.push(best);
        }
        stats.set("gold", button);
        stats.notes.insert("borders".into(), format!("{borders:?}"));
        let min_border = borders.iter().copied().fold(1.0, f32::min);
        if button > 0.53 && (tick.is_some() || min_border > 0.75) {
            let mut state = State::default();
            state.set("selected", (x, y));
            return state;
        }
        if button < 0.12 && min_border < 0.35 {
            let circle = im.crop_i(x - 18, y - 18, x + 18, y + 18);
            if tick.is_some() || ring_near_center(&circle) {
                let mut state = State::default();
                state.set("select", (x, y));
                return state;
            }
        }
        State::default()
    }

    pub fn levels(&self, gray: &Gray, stats: &mut Stats, box_: Option<(i32, i32, i32, i32)>) -> Vec<(i32, i32, f32)> {
        let h = gray.height as i32;
        let w = gray.width as i32;
        let (l, t, r, b) = box_.unwrap_or((0, 0, w, h));
        let l = l.max(0);
        let t = t.max(0);
        let roi = gray.crop_i(l, t, r, b);
        let mut peaks = Vec::new();
        for (scale, tpl) in &self.templates.levels {
            if roi.height < tpl.height || roi.width < tpl.width {
                continue;
            }
            let Some(map) = match_ccoeff_normed(&roi, tpl) else { continue };
            let (max, _, _) = map.max();
            stats.set(&format!("level34_{scale}"), max);
            if max < 0.78 {
                continue;
            }
            for (score, x, y) in local_peaks(&map, 0.78, 4) {
                peaks.push((
                    score,
                    x as i32 + tpl.width as i32 / 2 + l,
                    y as i32 + tpl.height as i32 / 2 + t,
                    *scale,
                ));
            }
        }
        peaks.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        let mut found = Vec::new();
        for (_, x, y, scale) in peaks {
            if !found.iter().any(|(a, b, _): &(i32, i32, f32)| (x - *a).abs() < 12 && (y - *b).abs() < 12) {
                found.push((x, y, scale));
            }
        }
        found
    }

    fn level_near(&self, gray: &Gray, x: i32, y: i32, stats: &mut Stats) -> Option<(i32, i32)> {
        self.levels(gray, stats, Some((x - 35, y + 20, x + 35, y + 78)))
            .first()
            .map(|hit| (hit.0, hit.1))
    }

    fn learned_base(&self, gray: &Gray, stats: &mut Stats) -> Option<(i32, i32)> {
        if self.labels.is_empty() {
            return None;
        }
        for (x, y, _) in self.levels(gray, stats, None) {
            for tpl in &self.labels {
                if let Some(pos) = self.find(
                    gray,
                    "learned",
                    Some((x - 132, y - 78, x + 132, y - 16)),
                    0.86,
                    None,
                    Some(tpl),
                ) {
                    stats.notes.insert("learned".into(), format!("{pos:?}"));
                    return Some(pos);
                }
            }
        }
        None
    }

    pub fn learn(&mut self, frame: &Bgr, pos: (i32, i32)) {
        let gray = frame.gray();
        let hits = self.levels(&gray, &mut Stats::default(), Some((pos.0 - 120, pos.1 + 15, pos.0 + 120, pos.1 + 255)));
        let Some(level) = (if hits.len() == 1 { Some(hits[0]) } else { None }) else {
            crate::logln!("点击附近未找到 34 级标志，跳过学习");
            return;
        };
        let x = level.0 + 2;
        let y = level.1 - (46.0 * level.2).round() as i32;
        let tpl = gray.crop_i(x - 118, y - 18, x + 118, y + 18);
        if tpl.width != 236 || tpl.height != 36 {
            crate::logln!("名称不完整，跳过学习");
            return;
        }
        for part in 0..4 {
            let slice = tpl.crop(part * 59, 0, 59, 36);
            if slice.stddev() < 16.0 {
                crate::logln!("名称不完整，跳过学习");
                return;
            }
        }
        if self.labels.iter().any(|old| patch_score(&tpl, old) > 0.96) {
            return;
        }
        if let Err(err) = std::fs::create_dir_all(&self.learned) {
            crate::logln!("模板保存失败 {err}");
            return;
        }
        let mut hasher = Sha256::new();
        hasher.update(&tpl.data);
        let name = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
        let path = self.learned.join(format!("label_{}.png", &name[..16]));
        if crate::frame::save_gray_png(&tpl, &path).is_ok() {
            self.labels.insert(0, tpl);
            crate::logln!("已学习目标名称 {}", path.display());
        }
    }

    fn map_candidate(name: &str, target: &str) -> bool {
        if name == target {
            return true;
        }
        target.matches('丶').count() == 1 && target.chars().count() >= 4 && name == target.replace('丶', "")
    }

    fn named_target(&self, color: &Bgr, gray: &Gray, state: &mut State, stats: &mut Stats) -> Result<()> {
        state.points.remove("base");
        if !state.has("selected") {
            return Ok(());
        }
        let target = self.target.as_deref().unwrap_or("");
        if let Some(header) = self.find(gray, "commander", None, 0.9, Some(stats), None) {
            let (x, y) = header;
            if x + 329 > gray.width as i32 || y < 39 {
                return Ok(());
            }
            let mut names = Vec::new();
            for dx in [48, 68] {
                names.push(fold_nick(predict(&color.crop_i(x + dx, y - 16, x + 329, y + 14))?.0.trim()));
            }
            let raw = predict(&color.crop_i(x + 18, y - 39, x + 141, y - 18))?.0;
            let normalized: String = raw.nfkc().collect();
            let re = Regex::new(r"\(\s*(\d{1,6})\s*,\s*(\d{1,6})\s*\)").unwrap();
            stats.notes.insert("nicknames".into(), format!("{names:?}"));
            stats.notes.insert("location".into(), raw);
            let Some(caps) = re.captures(&normalized) else { return Ok(()) };
            let folded_target = fold_nick(target);
            if !names.iter().all(|name| Self::map_candidate(name, &folded_target)) {
                return Ok(());
            }
            let coords = format!("{},{}", &caps[1], &caps[2]);
            if let Some(pin) = &self.pin {
                if pin != &coords {
                    return Ok(());
                }
            }
            state.coords = Some(coords);
            if let Some(attack) = self.find(gray, "attack", Some((x + 620, y + 130, x + 800, y + 305)), 0.87, Some(stats), None) {
                state.set("attack", attack);
            }
            return Ok(());
        }
        let mut hits = Vec::new();
        for (x, y, scale) in self.levels(gray, stats, None) {
            if y < 150 {
                continue;
            }
            let mut readings = Vec::new();
            for nominal in [195.0, 148.0, 240.0] {
                let width = (nominal * scale).round() as i32;
                if x < width || x + width > gray.width as i32 {
                    continue;
                }
                let crop = color.crop_i(
                    x - width,
                    y - (68.0 * scale).round() as i32,
                    x + width,
                    y - (24.0 * scale).round() as i32,
                );
                let text = predict(&crop)?.0;
                let name = fold_nick(text.rsplit(|c| c == ']' || c == '】' || c == '］').next().unwrap_or("").trim());
                readings.push(name.clone());
                if name == fold_nick(target) {
                    break;
                }
            }
            let folded_target = fold_nick(target);
            if readings.iter().any(|t| t == &folded_target) || readings.iter().filter(|t| Self::map_candidate(t, &folded_target)).count() >= 2 {
                hits.push((x, y, scale));
            }
        }
        if hits.len() == 1 {
            let (x, y, scale) = hits[0];
            state.set("level34", (x, y));
            state.set("base", (x + 2, y - (46.0 * scale).round() as i32));
        } else if hits.is_empty() {
            if self.pin.is_some() && !self.labels.is_empty() {
                if let Some(pos) = self.learned_base(gray, stats) {
                    state.set("base", pos);
                    state.set("level34", (pos.0 - 2, pos.1 + 46));
                }
            }
        } else {
            stats.notes.insert("同名候选".into(), hits.len().to_string());
        }
        Ok(())
    }

    pub fn inspect(&self, im: &Bgr, stats: &mut Stats, panel_only: bool) -> Result<State> {
        let color = im;
        let gray = color.gray();
        let h = gray.height as i32;
        let w = gray.width as i32;
        if let Some(close) = self.find(&gray, "close", Some((w - 125, 0, w, 150)), 0.87, Some(stats), None) {
            let (x, y) = close;
            if self.find(&gray, "navy", Some((x - 240, y - 35, x - 130, y + 35)), 0.87, Some(stats), None).is_none() {
                return Ok(State::default());
            }
            let mut state = State::default();
            state.set("close", close);
            for n in 0..2 {
                let row = y + 136 * n;
                if let Some(p) = self.find(&gray, "full", Some((x - 147, row + 39, x + 13, row + 78)), 0.94, None, None) {
                    state.set(&format!("full{n}"), p);
                }
                if let Some(p) = self.find(&gray, "empty", Some((x - 170, row + 37, x + 15, row + 83)), 0.94, None, None) {
                    state.set(&format!("empty{n}"), p);
                }
                if let Some(p) = self.find(&gray, "train", Some((x - 165, row + 90, x - 5, row + 170)), 0.87, None, None) {
                    state.set(&format!("train{n}"), p);
                }
            }
            return Ok(state);
        }
        let mut state = if panel_only { State::default() } else { self.selection(color, &gray, stats) };
        if let Some(open) = self.find(&gray, "open", Some((w - 145, h - 85, w, h)), 0.87, Some(stats), None) {
            state.set("open", open);
        } else if let Some(open) = self.find(&gray, "formation_icon", Some((w - 145, h - 100, w - 15, h - 16)), 0.91, Some(stats), None) {
            state.set("open", open);
        }
        if panel_only {
            return Ok(state);
        }
        if self.target.is_some() {
            self.named_target(color, &gray, &mut state, stats)?;
            return Ok(state);
        }
        for key in ["base", "base_menu"] {
            if let Some(point) = self.find(&color.red_channel(), key, None, 0.76, Some(stats), None) {
                let (x, y) = point;
                let label = color.crop_i(x - 127, y - 18, x + 127, y + 18);
                let mut hits = 0usize;
                let total = label.width * label.height;
                for i in 0..total {
                    let g = label.data[i * 3 + 1] as i16;
                    let r = label.data[i * 3 + 2] as i16;
                    if r - g > 55 {
                        hits += 1;
                    }
                }
                if total > 0 && hits as f32 / total as f32 > 0.09 {
                    state.set("base", point);
                    break;
                }
            }
        }
        if !state.has("base") {
            for (key, point, tpl) in self.white_candidates(&gray, stats) {
                let (x, y) = point;
                let th = tpl.height as i32;
                let tw = tpl.width as i32;
                let label = gray.crop_i(x - tw / 2, y - th / 2, x - tw / 2 + tw, y - th / 2 + th);
                if label.width != tpl.width || label.height != tpl.height {
                    continue;
                }
                let mut hi = 0.0;
                let mut hi_n = 0.0;
                let mut lo = 0.0;
                let mut lo_n = 0.0;
                for i in 0..tpl.data.len() {
                    if tpl.data[i] > 190 {
                        hi += label.data[i] as f32;
                        hi_n += 1.0;
                    } else if tpl.data[i] < 90 {
                        lo += label.data[i] as f32;
                        lo_n += 1.0;
                    }
                }
                let contrast = if hi_n > 0.0 && lo_n > 0.0 { hi / hi_n - lo / lo_n } else { 0.0 };
                let split = (tw as f32 * 0.39) as usize;
                let tag = patch_score(&label.crop(0, 0, split, label.height), &tpl.crop(0, 0, split, tpl.height));
                let player = patch_score(
                    &label.crop(split, 0, label.width - split, label.height),
                    &tpl.crop(split, 0, tpl.width - split, tpl.height),
                );
                stats.notes.insert(
                    format!("{key}_detail"),
                    format!("pos={point:?} contrast={contrast:.1} tag={tag:.3} player={player:.3}"),
                );
                if contrast >= 28.0 && tag >= 0.52 && player >= 0.66 {
                    state.set("base", point);
                    break;
                }
            }
        }
        if let Some((x, y)) = state.get("base") {
            if let Some(level) = self.level_near(&gray, x, y, stats) {
                state.set("level34", level);
            }
        }
        if !state.has("level34") && !self.labels.is_empty() && state.has("selected") {
            if let Some(pos) = self.learned_base(&gray, stats) {
                state.set("base", pos);
                if let Some(level) = self.level_near(&gray, pos.0, pos.1, stats) {
                    state.set("level34", level);
                }
            }
        }
        if state.has("selected") {
            if let Some(pos) = self.find(&gray, "coords", None, 0.94, Some(stats), None) {
                let (x, y) = pos;
                if self.find(&gray, "name", Some((x + 130, y - 3, x + 270, y + 55)), 0.92, Some(stats), None).is_some() {
                    if let Some(attack) = self.find(&gray, "attack", Some((x + 540, y + 170, x + 710, y + 330)), 0.87, Some(stats), None) {
                        state.set("attack", attack);
                    }
                }
            }
        }
        Ok(state)
    }
}

fn ring_near_center(circle: &Gray) -> bool {
    if circle.width < 36 || circle.height < 36 {
        return false;
    }
    let cx = 18.0;
    let cy = 18.0;
    for radius in 12..=17 {
        let mut dark = 0;
        let mut total = 0;
        for angle in 0..36 {
            let rad = angle as f32 * std::f32::consts::TAU / 36.0;
            let x = (cx + radius as f32 * rad.cos()).round() as i32;
            let y = (cy + radius as f32 * rad.sin()).round() as i32;
            if x >= 0 && y >= 0 && (x as usize) < circle.width && (y as usize) < circle.height {
                total += 1;
                if circle.pixel(x as usize, y as usize) < 90 {
                    dark += 1;
                }
            }
        }
        if total > 0 && dark as f32 / total as f32 > 0.55 {
            return true;
        }
    }
    false
}

pub fn full(state: &State) -> bool {
    (0..2).all(|i| state.has(&format!("full{i}")) && !state.has(&format!("train{i}")))
}

fn fold_nick(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '、' | '·' | '•' => '丶',
            other => other,
        })
        .collect()
}
