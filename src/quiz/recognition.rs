use super::*;

pub fn recognize(frame: &Bgr, bank: &[QuizItem]) -> Result<QuizHit> {
    let (view, offset_x, offset_y) = answer_view(frame);
    let mut screen = read_screen(&view, view.width != frame.width || view.height != frame.height)?;
    for click in &mut screen.clicks {
        click.0 += offset_x as i32;
        click.1 += offset_y as i32;
    }
    let revealed = scan_reveal_choice(frame).or_else(|| revealed_choice(frame, &screen.clicks));
    let matched = best_question(bank, &screen.question);
    let (item_id, version, question, mut answer, score) = if let Some((item, score)) = matched {
        let cleaned = clean_answer(&item.answer);
        let answer = if usable_answer(&cleaned) { cleaned } else { String::new() };
        (item.id, item.version.clone(), item.question.clone(), answer, score)
    } else {
        (0, String::new(), String::new(), String::new(), 0.0)
    };
    let mut choice = if answer.is_empty() {
        None
    } else {
        best_choice(&answer, &screen.options)
    };
    if revealed.is_some() && choice != revealed {
        choice = revealed.clone();
        answer.clear();
        if let Some(label) = revealed.as_deref() {
            if let Some(index) = ["A", "B", "C", "D"].iter().position(|item| *item == label) {
                if let Some(option) = screen.options.get(index).filter(|text| !text.is_empty()) {
                    answer = option.clone();
                    choice = Some(label.to_string());
                }
            }
        }
    }
    Ok(QuizHit {
        id: item_id,
        version,
        question,
        answer,
        score,
        choice,
        options: screen.options,
        ocr_question: screen.question,
        revealed: revealed.is_some(),
        clicks: screen.clicks,
    })
}

pub fn scan_reveal_choice(frame: &Bgr) -> Option<String> {
    let (view, _, _) = answer_view(frame);
    let tight = view.width != frame.width || view.height != frame.height;
    scan_reveal_in(&view, tight)
}

fn scan_reveal_in(frame: &Bgr, tight: bool) -> Option<String> {
    let x0 = if tight { frame.width * 4 / 100 } else { frame.width * 30 / 100 };
    let x1 = if tight { frame.width * 96 / 100 } else { frame.width * 92 / 100 };
    let mid_default = if tight { frame.width * 50 / 100 } else { frame.width * 58 / 100 };
    let (y0, y1, split_y, mid_x) = if let Some((row_a, row_b)) = option_rows(frame, tight) {
        let y0 = row_a.y0.saturating_sub(frame.height * 2 / 100);
        let y1 = (row_b.y1 + frame.height * 2 / 100).min(frame.height);
        let split_y = (row_a.y1 + row_b.y0) / 2;
        (y0, y1, split_y, mid_default)
    } else {
        (
            frame.height * 62 / 100,
            frame.height * 92 / 100,
            option_split_y(frame, frame.height * 62 / 100, frame.height * 92 / 100),
            mid_default,
        )
    };
    let mut counts = [0usize; 4];
    let mut y = y0;
    while y < y1.min(frame.height) {
        let mut x = x0;
        while x < x1.min(frame.width) {
            if correct_green(frame.pixel(x, y)) {
                let right = x >= mid_x;
                let lower = y >= split_y;
                let index = match (lower, right) {
                    (false, false) => 0,
                    (false, true) => 1,
                    (true, false) => 2,
                    (true, true) => 3,
                };
                counts[index] += 1;
            }
            x += 2;
        }
        y += 2;
    }
    let (index, count) = counts.iter().enumerate().max_by_key(|(_, count)| *count)?;
    let min_green = ((frame.width * frame.height) / 1500).max(400);
    if *count < min_green {
        return None;
    }
    let second = counts.iter().enumerate().filter(|(i, _)| *i != index).map(|(_, count)| *count).max().unwrap_or(0);
    if *count < second.saturating_mul(3).max(min_green) {
        return None;
    }
    ["A", "B", "C", "D"].get(index).map(|label| (*label).to_string())
}

fn option_split_y(frame: &Bgr, y0: usize, y1: usize) -> usize {
    let x0 = frame.width * 30 / 100;
    let x1 = frame.width * 92 / 100;
    let min_lit = (frame.width * 16 / 1024).max(12);
    let mut bands = Vec::new();
    let mut start: Option<usize> = None;
    for y in y0..y1.min(frame.height) {
        let mut lit = 0usize;
        let mut x = x0;
        while x < x1.min(frame.width) {
            let pixel = frame.pixel(x, y);
            if light(pixel) || correct_green(pixel) {
                lit += 1;
            }
            x += 2;
        }
        if lit >= min_lit {
            if start.is_none() {
                start = Some(y);
            }
        } else if let Some(begin) = start.take() {
            if y > begin + 4 {
                bands.push((begin, y));
            }
        }
    }
    if let Some(begin) = start {
        bands.push((begin, y1.min(frame.height)));
    }
    if bands.len() >= 2 {
        (bands[0].1 + bands[1].0) / 2
    } else {
        frame.height * 74 / 100
    }
}

fn revealed_choice(frame: &Bgr, clicks: &[(i32, i32)]) -> Option<String> {
    let labels = ["A", "B", "C", "D"];
    let box_w = (frame.width * 90 / 1024).max(36) as i32;
    let box_h = (frame.height * 28 / 597).max(16) as i32;
    let mut best: Option<(usize, usize)> = None;
    for (index, &(x, y)) in clicks.iter().enumerate() {
        let mut count = 0usize;
        let x0 = (x - box_w).max(0) as usize;
        let y0 = (y - box_h).max(0) as usize;
        let x1 = ((x + box_w) as usize).min(frame.width);
        let y1 = ((y + box_h) as usize).min(frame.height);
        for yy in y0..y1 {
            for xx in x0..x1 {
                if correct_green(frame.pixel(xx, yy)) {
                    count += 1;
                }
            }
        }
        if best.is_none_or(|(_, prev)| count > prev) {
            best = Some((index, count));
        }
    }
    let (index, count) = best?;
    let min_green = ((frame.width * frame.height) / 1500).max(400);
    if count < min_green {
        return None;
    }
    labels.get(index).map(|label| (*label).to_string())
}

fn correct_green(pixel: [u8; 3]) -> bool {
    let [b, g, r] = pixel;
    let g = g as i16;
    let r = r as i16;
    let b = b as i16;
    g > 130 && g > r + 28 && g > b + 16
}

fn best_question<'a>(bank: &'a [QuizItem], ocr: &str) -> Option<(&'a QuizItem, f32)> {
    let mut best: Option<(&QuizItem, f32)> = None;
    for item in bank {
        let score = similarity(&item.question, ocr);
        if score == 1.0 {
            return Some((item, score));
        }
        if best.as_ref().is_none_or(|(_, prev)| score > *prev) {
            best = Some((item, score));
        }
    }
    best.filter(|(_, score)| *score >= 0.55)
}

pub(super) fn exact_choice(hit: &QuizHit) -> bool {
    if hit.revealed || hit.score != 1.0 || hit.options.len() != 4 || hit.clicks.len() != 4
        || !usable_answer(&hit.answer) || normalize(&hit.question) != normalize(&hit.ocr_question)
    {
        return false;
    }
    let mut unique = std::collections::HashSet::new();
    let mut matched = false;
    for (i, option) in hit.options.iter().enumerate() {
        if !usable_answer(option) || !unique.insert(fold_match(option)) {
            return false;
        }
        if option.trim() == hit.answer.trim() {
            matched = hit.choice.as_deref() == Some(["A", "B", "C", "D"][i]);
        }
    }
    matched
}

pub(super) fn best_choice(answer: &str, options: &[String]) -> Option<String> {
    let labels = ["A", "B", "C", "D"];
    let folded_answer = fold_match(answer);
    let mut best: Option<(usize, f32)> = None;
    for (index, option) in options.iter().enumerate() {
        let folded_option = fold_match(option);
        let score = similarity(&folded_answer, &folded_option);
        let better = match best {
            None => true,
            Some((_, prev)) if score > prev + 0.001 => true,
            Some((prev_index, prev)) if (score - prev).abs() <= 0.001 => {
                let prev_len = fold_match(&options[prev_index]).chars().count();
                let cur_len = folded_option.chars().count();
                let answer_len = folded_answer.chars().count();
                cur_len.abs_diff(answer_len) < prev_len.abs_diff(answer_len)
            }
            _ => false,
        };
        if better {
            best = Some((index, score));
        }
    }
    let (index, score) = best?;
    if score < 0.55 {
        return None;
    }
    labels.get(index).map(|label| (*label).to_string())
}

fn fold_match(text: &str) -> String {
    let folded: String = normalize(text)
        .replace('Ⅱ', "II")
        .replace('Ⅲ', "III")
        .replace('Ⅳ', "IV")
        .replace('Ⅰ', "I")
        .chars()
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    normalize_kind_ocr(&folded)
}

pub fn normalize(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_whitespace() && !matches!(ch, '，' | ',' | '。' | '.' | '？' | '?' | '！' | '!' | '：' | ':' | '；' | ';' | '、' | '"' | '“' | '”' | '\'' | '‘' | '’' | '（' | '）' | '(' | ')' | ' ' | '　'))
        .collect()
}

pub fn similarity(left: &str, right: &str) -> f32 {
    let a = normalize(left);
    let b = normalize(right);
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let a_count = a.chars().count();
    let b_count = b.chars().count();
    if a.contains(&b) || b.contains(&a) {
        let short = a_count.min(b_count) as f32;
        let long = a_count.max(b_count) as f32;
        if short >= 2.0 {
            return 0.72 + 0.28 * (short / long);
        }
    }
    let grams = |text: &str| -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        if chars.len() < 2 {
            return chars.into_iter().map(|ch| ch.to_string()).collect();
        }
        chars.windows(2).map(|pair| pair.iter().collect()).collect()
    };
    let left_grams = grams(&a);
    let right_grams = grams(&b);
    if left_grams.is_empty() || right_grams.is_empty() {
        return 0.0;
    }
    let mut shared = 0usize;
    let mut used = vec![false; right_grams.len()];
    for gram in &left_grams {
        if let Some(pos) = right_grams.iter().enumerate().find(|(i, item)| !used[*i] && *item == gram).map(|(i, _)| i) {
            used[pos] = true;
            shared += 1;
        }
    }
    (2.0 * shared as f32) / (left_grams.len() + right_grams.len()) as f32
}

struct ScreenRead {
    question: String,
    options: Vec<String>,
    clicks: Vec<(i32, i32)>,
}

fn answer_roi(frame: &Bgr) -> (usize, usize, usize, usize) {
    if frame.width == 0 || frame.height.saturating_mul(100) / frame.width.max(1) < 45 {
        return (0, 0, frame.width, frame.height);
    }
    let y = frame.height * 47 / 100;
    let right = (frame.width * 92 / 100).min(frame.width);
    let bottom = (frame.height * 96 / 100).min(frame.height);
    let x = answer_left(frame);
    (x, y, right.saturating_sub(x), bottom.saturating_sub(y))
}

fn answer_left(frame: &Bgr) -> usize {
    if let Some(player_right) = player_column_right(frame) {
        let pad = (frame.width * 2 / 100).max(8);
        return (player_right + pad).min(frame.width * 32 / 100);
    }
    frame.width * 24 / 100
}

fn player_column_right(frame: &Bgr) -> Option<usize> {
    let y0 = frame.height * 62 / 100;
    let y1 = (frame.height * 92 / 100).min(frame.height);
    let x1 = (frame.width * 42 / 100).min(frame.width);
    if y1 <= y0 + 4 || x1 < 16 {
        return None;
    }
    let mut cols = vec![0usize; x1];
    let mut y = y0;
    while y < y1 {
        for x in 0..x1 {
            if light(frame.pixel(x, y)) {
                cols[x] += 1;
            }
        }
        y += 2;
    }
    let min_hits = 3usize;
    let min_width = (frame.width * 12 / 1024).max(8);
    let merge_gap = (frame.width * 3 / 100).max(12);
    let mut clusters = Vec::new();
    let mut start: Option<usize> = None;
    let mut prev = 0usize;
    for x in 0..x1 {
        if cols[x] >= min_hits {
            if start.is_none() {
                start = Some(x);
            } else if x > prev + merge_gap {
                if let Some(left) = start {
                    if prev + 1 - left >= min_width {
                        clusters.push((left, prev));
                    }
                }
                start = Some(x);
            }
            prev = x;
        }
    }
    if let Some(left) = start {
        if prev + 1 - left >= min_width {
            clusters.push((left, prev));
        }
    }
    let (left, mut right) = *clusters.first()?;
    if left > frame.width * 28 / 100 {
        return None;
    }
    for &(next_left, next_right) in clusters.iter().skip(1) {
        if next_left > right + merge_gap {
            break;
        }
        right = next_right;
    }
    Some(right)
}

fn answer_view(frame: &Bgr) -> (Bgr, usize, usize) {
    let (x, y, w, h) = answer_roi(frame);
    (frame.crop(x, y, w, h), x, y)
}

#[derive(Debug)]
pub(super) struct NoQuestion;
impl std::fmt::Display for NoQuestion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("没有识别到竞答题目区域")
    }
}
impl std::error::Error for NoQuestion {}

fn read_screen(frame: &Bgr, tight: bool) -> Result<ScreenRead> {
    let Some((question_band, row_a, row_b)) = quiz_layout(frame, tight) else {
        bail!(NoQuestion);
    };
    let (row_a, row_b) = align_option_rows(&row_a, &row_b);
    let question = clean_question(&ocr_widest_cluster(frame, &question_band)?);
    let (mut options, mut clicks) = split_row(frame, &row_a)?;
    let (row_options, row_clicks) = split_row(frame, &row_b)?;
    options.extend(row_options);
    clicks.extend(row_clicks);
    let filled = options.iter().filter(|option| option.chars().count() >= 1).count();
    if question.chars().count() < 6 || filled < 3 || !looks_like_quiz(&question, &options) {
        bail!(NoQuestion);
    }
    let options = options.into_iter().map(|option| clean_answer(&option)).collect();
    Ok(ScreenRead { question, options, clicks })
}

fn looks_like_quiz(question: &str, options: &[String]) -> bool {
    if rest_or_lobby(question) {
        return false;
    }
    if question.contains("服务器") || question.contains("高分榜") {
        return false;
    }
    if options.iter().filter(|option| option.contains("服务器")).count() >= 2 {
        return false;
    }
    if options.iter().any(|option| rest_or_lobby(option)) {
        return false;
    }
    question_formed(question)
}

pub(super) fn quiz_frame_ready(frame: &Bgr) -> bool {
    let (view, _, _) = answer_view(frame);
    let tight = view.width != frame.width || view.height != frame.height;
    quiz_layout(&view, tight).is_some()
}

fn rest_or_lobby(text: &str) -> bool {
    [
        "好好休息",
        "身体健康",
        "深夜已至",
        "报名人数",
        "积分进度",
        "参与联盟答",
        "联盟积分奖励",
        "个人积分进度",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

pub(super) fn question_formed(text: &str) -> bool {
    if !readable_question(text) || rest_or_lobby(text) {
        return false;
    }
    if text.contains('？') || text.contains('?') || text.contains('：') || text.contains(':') {
        return true;
    }
    text.chars()
        .rev()
        .find(|ch| !ch.is_whitespace())
        .is_some_and(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
}

fn useful_bands(frame: &Bgr, tight: bool) -> Vec<Band> {
    let min_pixels = (frame.width * 55 / 1024).max(36);
    merge_bands(text_bands(frame, tight))
        .into_iter()
        .filter(|band| {
            band.pixels > min_pixels
                && band.y1 > band.y0 + 6
                && band.y0 < frame.height * 92 / 100
        })
        .collect()
}

fn quiz_layout(frame: &Bgr, tight: bool) -> Option<(Band, Band, Band)> {
    let bands = useful_bands(frame, tight);
    let min_width = frame.width * 28 / 100;
    let min_height = if frame.height >= 400 {
        (frame.height * 28 / 1000).max(15)
    } else {
        12
    };
    let option_top = if tight || frame.height < 500 {
        frame.height * 28 / 100
    } else {
        frame.height * 58 / 100
    };
    let rows: Vec<Band> = bands
        .iter()
        .filter(|band| {
            band.y0 >= option_top
                && band.y1.saturating_sub(band.y0) >= min_height
                && band.x1.saturating_sub(band.x0) >= min_width
        })
        .cloned()
        .collect();
    let (row_a, row_b) = option_row_pair(&rows, frame.height)?;
    if row_b.y0 <= row_a.y1 {
        return None;
    }
    let question = bands
        .iter()
        .filter(|band| band.y1 <= row_a.y0)
        .max_by_key(|band| band.pixels)?
        .clone();
    Some((question, row_a, row_b))
}

fn option_row_pair(rows: &[Band], height: usize) -> Option<(Band, Band)> {
    if rows.len() < 2 {
        return None;
    }
    let min_gap = (height * 4 / 100).max(14);
    let mut best: Option<(usize, usize, usize)> = None;
    for i in 0..rows.len() {
        for j in (i + 1)..rows.len() {
            if rows[j].y0 < rows[i].y1.saturating_add(min_gap) {
                continue;
            }
            let score = rows[i].pixels + rows[j].pixels;
            let better = match best {
                Some((best_i, best_j, best_score)) => {
                    score > best_score || (score == best_score && rows[j].y0 > rows[best_j].y0) || (score == best_score && rows[j].y0 == rows[best_j].y0 && rows[i].y0 > rows[best_i].y0)
                }
                None => true,
            };
            if better {
                best = Some((i, j, score));
            }
        }
    }
    let (i, j, _) = best?;
    Some((rows[i].clone(), rows[j].clone()))
}

fn option_rows(frame: &Bgr, tight: bool) -> Option<(Band, Band)> {
    let (_, row_a, row_b) = quiz_layout(frame, tight)?;
    Some((row_a, row_b))
}

fn merge_bands(bands: Vec<Band>) -> Vec<Band> {
    let mut merged: Vec<Band> = Vec::new();
    for band in bands {
        if let Some(prev) = merged.last_mut() {
            if band.y0 <= prev.y1 + 4 {
                prev.y1 = prev.y1.max(band.y1);
                prev.x0 = prev.x0.min(band.x0);
                prev.x1 = prev.x1.max(band.x1);
                prev.pixels += band.pixels;
                continue;
            }
        }
        merged.push(band);
    }
    merged
}

fn readable_question(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 6 {
        return false;
    }
    let cjk = chars.iter().filter(|ch| ('\u{4e00}'..='\u{9fff}').contains(*ch)).count();
    let junk = chars.iter().filter(|ch| matches!(ch, '+' | '*' | '^' | '·' | '`' | '~')).count();
    cjk >= 6 && junk == 0 && cjk * 2 >= chars.len()
}

pub(super) fn usable_answer(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || matches!(text, "正确" | "KC" | "K0" | "KO" | "Kc" | "www" | "X" | "x") {
        return false;
    }
    if rest_or_lobby(text) {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() == 1 && !chars[0].is_ascii_digit() {
        return false;
    }
    let latin = chars.iter().filter(|ch| ch.is_ascii_alphabetic()).count();
    let cjk = chars.iter().filter(|ch| ('\u{4e00}'..='\u{9fff}').contains(*ch)).count();
    let digits = chars.iter().filter(|ch| ch.is_ascii_digit()).count();
    if latin >= 2 && cjk == 0 && digits == 0 {
        return false;
    }
    if cjk == 0 && latin >= 3 && digits >= 1 && chars.len() <= 6 && !text.contains('-') && !text.contains('/') {
        return false;
    }
    if cjk == 0 && latin >= 8 {
        return false;
    }
    if cjk == 0 && latin >= 6 && chars.len() >= 10 {
        return false;
    }
    let roman_only = chars
        .iter()
        .filter(|ch| ch.is_ascii_alphabetic())
        .all(|ch| matches!(ch.to_ascii_uppercase(), 'I' | 'V' | 'X'));
    if cjk > 0 && latin > 0 && digits > 0 && !roman_only && !text.contains('%') {
        return false;
    }
    true
}

pub(super) fn clean_answer(text: &str) -> String {
    let mut text = strip_option_noise(text.trim().trim_end_matches("正确").trim());
    if text.contains(' ') {
        let parts: Vec<&str> = text.split_whitespace().collect();
        if parts.len() >= 2 && parts.last().is_some_and(|tail| tail.chars().count() <= 2) {
            text = parts[..parts.len() - 1].join("");
        } else {
            text = parts.join("");
        }
    }
    strip_model_suffix(&strip_cjk_latin_junk(&text))
        .trim_end_matches('_')
        .trim()
        .to_string()
}

fn strip_cjk_latin_junk(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut end = chars.len();
    while end > 0 && chars[end - 1].is_ascii_alphabetic() {
        end -= 1;
    }
    if end > 0 && end < chars.len() && ('\u{4e00}'..='\u{9fff}').contains(&chars[end - 1]) {
        let roman = chars[end..].iter().all(|ch| matches!(ch.to_ascii_uppercase(), 'I' | 'V' | 'X'));
        if !roman {
            return chars[..end].iter().collect();
        }
    }
    text.to_string()
}

fn strip_model_suffix(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let Some(last_digit) = chars.iter().rposition(|ch| ch.is_ascii_digit()) else {
        return text.to_string();
    };
    let suffix = &chars[last_digit + 1..];
    if suffix.len() >= 2
        && suffix.iter().all(|ch| ch.is_ascii_alphabetic())
        && chars[..=last_digit].iter().any(|ch| ch.is_ascii_alphabetic())
    {
        chars[..=last_digit].iter().collect()
    } else {
        text.to_string()
    }
}

fn junk_extension(old: &str, new: &str) -> bool {
    let old = normalize(old);
    let new = normalize(new);
    if old.is_empty() || new.len() <= old.len() || !new.starts_with(&old) {
        return false;
    }
    let extra = &new[old.len()..];
    extra.chars().all(|ch| ch.is_ascii_alphabetic())
        || extra.chars().count() <= 2 && extra.chars().all(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch) || ch.is_ascii_alphabetic())
}

pub(super) fn should_replace_answer(old: &str, new: &str) -> bool {
    if old == new || !usable_answer(new) || junk_extension(old, new) {
        return false;
    }
    if usable_answer(old) {
        let old_n = normalize(old);
        let new_n = normalize(new);
        if old_n.contains(&new_n) {
            return false;
        }
        if similarity(old, new) >= 0.72 && new_n.chars().count() < old_n.chars().count() {
            return false;
        }
    }
    true
}

fn option_quality(hit: &QuizHit) -> usize {
    hit.options
        .iter()
        .map(|option| {
            let cleaned = clean_answer(option);
            if !usable_answer(&cleaned) {
                0
            } else if cleaned != option.trim() {
                1
            } else {
                2
            }
        })
        .sum()
}

pub(super) fn keep_cache(cache: Option<&QuizHit>, hit: &QuizHit) -> bool {
    let Some(cache) = cache else {
        return question_formed(&hit.ocr_question);
    };
    if !question_formed(&hit.ocr_question) {
        return false;
    }
    let same = similarity(&cache.ocr_question, &hit.ocr_question) >= 0.45;
    if !same {
        return option_quality(hit) >= 3;
    }
    if hit.revealed && !cache.revealed {
        return false;
    }
    if option_quality(hit) > option_quality(cache) {
        return true;
    }
    if option_quality(hit) < option_quality(cache) {
        return false;
    }
    hit.score >= cache.score || hit.revealed == cache.revealed
}

#[derive(Clone)]
struct Band {
    y0: usize,
    y1: usize,
    x0: usize,
    x1: usize,
    pixels: usize,
}

fn text_bands(frame: &Bgr, tight: bool) -> Vec<Band> {
    let x_from = if tight { frame.width * 2 / 100 } else { frame.width * 22 / 100 };
    let x_to = if tight { frame.width * 98 / 100 } else { frame.width * 92 / 100 };
    let y_from = if tight || frame.height < 500 {
        frame.height * 4 / 100
    } else {
        frame.height * 40 / 100
    };
    let y_to = if tight { frame.height * 98 / 100 } else { frame.height };
    let min_lit = (frame.width * 10 / 1024).max(8);
    let mut rows = Vec::new();
    for y in y_from..y_to.min(frame.height) {
        let mut xs = Vec::new();
        for x in x_from..x_to.min(frame.width) {
            if light(frame.pixel(x, y)) {
                xs.push(x);
            }
        }
        if xs.len() > min_lit {
            rows.push((y, xs[0], *xs.last().unwrap(), xs.len()));
        } else {
            rows.push((y, 0, 0, 0));
        }
    }
    let mut bands = Vec::new();
    let mut current: Option<Band> = None;
    for (y, x0, x1, count) in rows {
        if count == 0 {
            if let Some(band) = current.take() {
                bands.push(band);
            }
            continue;
        }
        if let Some(band) = current.as_mut() {
            band.y1 = y + 1;
            band.x0 = band.x0.min(x0);
            band.x1 = band.x1.max(x1);
            band.pixels += count;
        } else {
            current = Some(Band { y0: y, y1: y + 1, x0, x1, pixels: count });
        }
    }
    if let Some(band) = current {
        bands.push(band);
    }
    bands
}

fn light(pixel: [u8; 3]) -> bool {
    let [b, g, r] = pixel;
    r > 160 && g > 155 && b > 140 && r.abs_diff(b) < 45
}

fn clean_question(text: &str) -> String {
    let trimmed = text.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    let mut index = 0usize;
    while index < chars.len() && chars[index].is_ascii_digit() {
        index += 1;
    }
    if index > 0 && index < chars.len() && chars[index] == '/' {
        index += 1;
        while index < chars.len() && chars[index].is_ascii_digit() {
            index += 1;
        }
        return chars[index..].iter().collect::<String>().trim().to_string();
    }
    trimmed.to_string()
}

fn ocr_widest_cluster(frame: &Bgr, band: &Band) -> Result<String> {
    let mut groups = clusters(frame, band);
    if groups.len() >= 2 {
        let first_w = groups[0].1.saturating_sub(groups[0].0);
        let gap = groups[1].0.saturating_sub(groups[0].1);
        if first_w < frame.width * 4 / 100 && gap > frame.width * 2 / 100 {
            groups.remove(0);
        }
    }
    if let (Some(first), Some(last)) = (groups.first(), groups.last()) {
        return ocr_rect(frame, first.0, band.y0, last.1 + 1, band.y1);
    }
    ocr_rect(frame, band.x0, band.y0, band.x1 + 1, band.y1)
}

fn align_option_rows(row_a: &Band, row_b: &Band) -> (Band, Band) {
    let x0 = row_a.x0.min(row_b.x0);
    let x1 = row_a.x1.max(row_b.x1);
    (
        Band { y0: row_a.y0, y1: row_a.y1, x0, x1, pixels: row_a.pixels },
        Band { y0: row_b.y0, y1: row_b.y1, x0, x1, pixels: row_b.pixels },
    )
}

fn split_row(frame: &Bgr, band: &Band) -> Result<(Vec<String>, Vec<(i32, i32)>)> {
    let mid = row_mid(frame, band);
    let y = ((band.y0 + band.y1) / 2) as i32;
    let cards = option_card_spans(frame, band.y0, band.y1);
    let (left_x0, left_x1, right_x0, right_x1) = if let Some([left, right]) = cards {
        (left.0, left.1 + 1, right.0, right.1 + 1)
    } else {
        let right_edge = (frame.width * 96 / 100).max(band.x1 + 1).min(frame.width);
        (band.x0, mid, mid, right_edge)
    };
    let left_fallback = (((left_x0 + left_x1) / 2) as i32, y);
    let right_fallback = (((right_x0 + right_x1) / 2) as i32, y);
    let clicks = if let Some([left, right]) = cards {
        vec![
            (((left.0 + left.1) / 2) as i32, y),
            (((right.0 + right.1) / 2) as i32, y),
        ]
    } else {
        vec![
            option_card_click(frame, left_x0, left_x1, band.y0, band.y1, left_fallback),
            option_card_click(frame, right_x0, right_x1, band.y0, band.y1, right_fallback),
        ]
    };
    Ok((
        vec![
            read_option(frame, band.x0, band.y0, mid, band.y1, cards.map(|pair| pair[0]))?,
            read_option(frame, mid, band.y0, band.x1 + 1, band.y1, cards.map(|pair| pair[1]))?,
        ],
        clicks,
    ))
}

fn option_card_spans(frame: &Bgr, y0: usize, y1: usize) -> Option<[(usize, usize); 2]> {
    let y0 = y0.min(frame.height);
    let y1 = y1.min(frame.height);
    if y1 <= y0 + 4 || frame.width < 80 {
        return None;
    }
    let mut dens = vec![0usize; frame.width];
    for y in y0..y1 {
        for x in 0..frame.width {
            if card_fill(frame.pixel(x, y)) {
                dens[x] += 1;
            }
        }
    }
    let thresh = ((y1 - y0) / 4).max(3);
    let min_width = (frame.width * 12 / 100).max(48);
    let max_gap = (frame.width / 240).max(6);
    let min_x = frame.width * 18 / 100;
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;
    let mut last = 0usize;
    let mut gap = 0usize;
    for x in 0..frame.width {
        if dens[x] >= thresh {
            if start.is_none() {
                start = Some(x);
            }
            last = x;
            gap = 0;
        } else if start.is_some() {
            gap += 1;
            if gap > max_gap {
                let left = start.take().unwrap();
                if last + 1 - left >= min_width && (left + last) / 2 >= min_x {
                    spans.push((left, last));
                }
                gap = 0;
            }
        }
    }
    if let Some(left) = start {
        if last + 1 - left >= min_width && (left + last) / 2 >= min_x {
            spans.push((left, last));
        }
    }
    if spans.len() < 2 {
        return None;
    }
    spans.sort_by_key(|(left, right)| std::cmp::Reverse(right.saturating_sub(*left)));
    let mut picked = spans.into_iter().take(2).collect::<Vec<_>>();
    picked.sort_by_key(|(left, _)| *left);
    Some([picked[0], picked[1]])
}

fn option_card_click(
    frame: &Bgr,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
    fallback: (i32, i32),
) -> (i32, i32) {
    let y_mid = ((y0 + y1) / 2).min(frame.height.saturating_sub(1));
    let x0 = x0.min(frame.width);
    let x1 = x1.min(frame.width);
    if y1 <= y0 || x1 <= x0 + 24 {
        return fallback;
    }
    let min_width = (frame.width * 8 / 100).max(40);
    let max_gap = (frame.width * 2 / 100).max(18);
    let mut best = (0usize, 0usize, 0usize);
    for dy in [0isize, -4, 4, -8, 8] {
        let y = y_mid.saturating_add_signed(dy).min(frame.height.saturating_sub(1));
        if y < y0 || y >= y1 {
            continue;
        }
        let found = card_run(frame, x0, x1, y, max_gap);
        if found.2 > best.2 {
            best = found;
        }
    }
    if best.2 < min_width {
        return fallback;
    }
    (((best.0 + best.1) / 2) as i32, y_mid as i32)
}

fn card_run(frame: &Bgr, x0: usize, x1: usize, y: usize, max_gap: usize) -> (usize, usize, usize) {
    let mut best = (0usize, 0usize, 0usize);
    let mut run_start: Option<usize> = None;
    let mut gap = 0usize;
    let mut last_card = x0;
    for x in x0..x1 {
        if card_fill(frame.pixel(x, y)) {
            if run_start.is_none() {
                run_start = Some(x);
            }
            last_card = x;
            gap = 0;
        } else if run_start.is_some() {
            gap += 1;
            if gap > max_gap {
                let start = run_start.take().unwrap();
                let width = last_card.saturating_sub(start) + 1;
                if width > best.2 {
                    best = (start, last_card, width);
                }
                gap = 0;
            }
        }
    }
    if let Some(start) = run_start {
        let width = last_card.saturating_sub(start) + 1;
        if width > best.2 {
            best = (start, last_card, width);
        }
    }
    best
}

fn card_fill(pixel: [u8; 3]) -> bool {
    let [b, g, r] = pixel;
    g >= 88 && r >= 50 && b >= 68 && g.saturating_add(16) >= r && g.saturating_add(10) >= b && r < 160
}

fn row_mid(frame: &Bgr, band: &Band) -> usize {
    let groups = clusters(frame, band);
    let center = if band.x1 > band.x0 + 40 {
        (band.x0 + band.x1) / 2
    } else {
        frame.width * 58 / 100
    };
    let mut best_dist = usize::MAX;
    let mut mid = center;
    let min_gap = (frame.width / 80).max(12);
    for pair in groups.windows(2) {
        let gap = pair[1].0.saturating_sub(pair[0].1);
        let gap_mid = (pair[0].1 + pair[1].0) / 2;
        let dist = gap_mid.abs_diff(center);
        if gap >= min_gap && dist < frame.width * 18 / 100 && dist < best_dist {
            best_dist = dist;
            mid = gap_mid;
        }
    }
    mid.max(band.x0 + 8).min(band.x1.saturating_sub(8))
}

fn read_option(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize, card: Option<(usize, usize)>) -> Result<String> {
    if y1.saturating_sub(y0) > 40 {
        // A wrapped answer can share a band with the player column and avatar.
        // Use the card interior, not the midpoint of the visible text.
        if let Some((left, right)) = card {
            let w = right - left;
            let a = left + w * 13 / 100;
            let b = left + w * 78 / 100;
            let mut lines = text_lines(frame, a, y0, b, y1);
            // A single trailing character may form several short light bands.
            if lines.len() >= 2 && lines[0].1 - lines[0].0 >= 16 {
                let (top, end) = lines[0];
                let lower = end + 2;
                let bottom = (lower + end - top + 2).min(y1);
                if bottom > lower + 12 && lines[1].0 < lower + 10 {
                    lines = vec![(top, end), (lower, bottom)];
                }
            }
            // A short single-line option can have a score overlay beneath it.
            if lines.len() == 2 && glyph_span(frame, a, lines[0].0, b, lines[0].1)
                .is_some_and(|(l, r)| r - l > w * 36 / 100)
            {
                let mut text = String::new();
                for (top, bottom) in lines {
                    let (l, r) = glyph_span(frame, a, top, b, bottom).unwrap_or((a,b));
                    let part = ocr_option_rect(frame, l, top, r, bottom)?;
                    text.push_str(&clean_option(&part));
                }
                if usable_answer(&text) && !text.contains("已选择") { return Ok(text); }
            }
        }
    }
    let x0 = option_text_left(frame, x0, y0, x1, y1).unwrap_or(x0);
    let (x0, x1) = glyph_span(frame, x0, y0, x1, y1).unwrap_or((x0, x1));
    let text_x1 = option_text_right(frame, x0, y0, x1, y1);
    let lines = text_lines(frame, x0, y0, text_x1, y1);
    let short_row = y1.saturating_sub(y0) < (frame.height * 5 / 100).max(40);
    let mut raw = String::new();
    let split_lines = if lines.len() > 1 {
        lines.clone()
    } else if lines.first().is_some_and(|&(ly0, ly1)| ly1.saturating_sub(ly0) > 36) || (lines.is_empty() && y1 > y0 + 40) {
        option_text_gap(frame, x0, y0, text_x1, y1)
            .map(|gap| vec![(y0, gap), (gap, y1)])
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if split_lines.len() > 1 && !short_row {
        for &(ly0, ly1) in &split_lines {
            let line = clean_option(&ocr_option_rect(frame, x0, ly0, text_x1, ly1)?);
            let line = line.trim_end_matches("正确").trim().to_string();
            if line.is_empty() || line.contains("已选择") || line == "正确" {
                continue;
            }
            raw.push_str(&line);
        }
    } else {
        raw = clean_option(&ocr_option_rect(frame, x0, y0, text_x1, y1)?);
    }
    let mut text = strip_option_noise(&normalize_kind_ocr(raw.trim_end_matches("正确").trim()));
    if text.is_empty()
        || !usable_answer(&text)
        || (text.chars().count() == 1 && matches!(text.chars().next(), Some('A' | 'B' | 'C' | 'D' | 'a' | 'b' | 'c' | 'd')))
    {
        let cut = x0 + (text_x1.saturating_sub(x0)) * 62 / 100;
        if cut > x0 + 12 {
            let retry = clean_option(&ocr_option_rect(frame, x0, y0, cut, y1)?);
            let retry = strip_option_noise(&normalize_kind_ocr(retry.trim_end_matches("正确").trim()));
            if usable_answer(&retry) && (retry.chars().count() > text.chars().count() || !usable_answer(&text)) {
                text = retry;
            }
        }
    }
    if text.chars().count() == 1 && matches!(text.chars().next(), Some('A' | 'B' | 'C' | 'D' | 'a' | 'b' | 'c' | 'd')) {
        return Ok(String::new());
    }
    Ok(recover_roman(frame, x0, y0, text_x1, y1, &text))
}

fn normalize_kind_ocr(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= 2
        && chars.last() == Some(&'中')
        && chars[..chars.len() - 1].iter().all(|ch| ch.is_ascii_digit())
    {
        let mut fixed = chars;
        *fixed.last_mut().unwrap() = '种';
        return fixed.into_iter().collect();
    }
    text.to_string()
}

fn option_text_gap(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<usize> {
    let x0 = x0.min(frame.width);
    let x1 = x1.min(frame.width);
    let y0 = y0.min(frame.height);
    let y1 = y1.min(frame.height);
    if y1 < y0 + 36 || x1 <= x0 + 8 {
        return None;
    }
    let mid0 = y0 + (y1 - y0) / 3;
    let mid1 = y0 + (y1 - y0) * 2 / 3;
    let ink = |y: usize| {
        (x0..x1)
            .filter(|&x| {
                let [b, g, r] = frame.pixel(x, y);
                light([b, g, r]) || (r as u16 + g as u16 + b as u16) > 500
            })
            .count()
    };
    let mut best_y = mid0;
    let mut best_ink = usize::MAX;
    for y in mid0..mid1 {
        let count = ink(y);
        if count < best_ink {
            best_ink = count;
            best_y = y;
        }
    }
    let edge = ink(y0 + 4).max(ink(y1.saturating_sub(5)));
    if best_ink + 8 < edge && best_y > y0 + 8 && best_y + 8 < y1 {
        Some(best_y)
    } else {
        None
    }
}

fn text_lines(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<(usize, usize)> {
    let x0 = x0.min(frame.width);
    let x1 = x1.min(frame.width);
    let y0 = y0.min(frame.height);
    let y1 = y1.min(frame.height);
    let min_lit = ((x1.saturating_sub(x0)) / 18).max(4);
    let mut lines = Vec::new();
    let mut start: Option<usize> = None;
    for y in y0..y1 {
        let lit = (x0..x1).filter(|&x| light(frame.pixel(x, y))).count();
        if lit >= min_lit {
            if start.is_none() {
                start = Some(y);
            }
        } else if let Some(begin) = start.take() {
            if y > begin + 2 {
                lines.push((begin, y));
            }
        }
    }
    if let Some(begin) = start {
        if y1 > begin + 2 {
            lines.push((begin, y1));
        }
    }
    lines
}

fn option_text_left(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<usize> {
    let band = Band { y0, y1, x0, x1: x1.saturating_sub(1), pixels: 0 };
    let groups = clusters(frame, &band);
    if groups.is_empty() {
        return None;
    }
    let max_junk_w = (frame.width * 16 / 1024).max(14);
    let left_limit = x0 + (x1.saturating_sub(x0)) * 22 / 100;
    let mut index = 0usize;
    while index + 1 < groups.len() {
        let width = groups[index].1.saturating_sub(groups[index].0) + 1;
        if groups[index].0 < left_limit && width > max_junk_w {
            index += 1;
        } else {
            break;
        }
    }
    Some(groups[index].0.saturating_sub(4).max(x0))
}

fn option_text_right(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
    let width = x1.saturating_sub(x0);
    if width < 40 {
        return x1;
    }
    let band = Band { y0, y1, x0, x1: x1.saturating_sub(1), pixels: 0 };
    let groups = clusters(frame, &band);
    if groups.len() >= 2 {
        let (last_left, last_right) = groups[groups.len() - 1];
        let prev_right = groups[groups.len() - 2].1;
        let right_zone = x0 + width * 58 / 100;
        if last_left >= right_zone && last_left > prev_right + 8 {
            let mut green = 0usize;
            let mut total = 0usize;
            for y in y0..y1.min(frame.height) {
                for x in last_left..=last_right.min(frame.width.saturating_sub(1)) {
                    total += 1;
                    if bright_correct(frame.pixel(x, y)) || correct_green(frame.pixel(x, y)) {
                        green += 1;
                    }
                }
            }
            if total > 0 && green * 4 > total {
                return last_left.saturating_sub(4).max(x0 + 8);
            }
        }
    }
    let cut = x0 + width * 72 / 100;
    let mut green = 0usize;
    let mut total = 0usize;
    for y in y0..y1.min(frame.height) {
        for x in cut..x1.min(frame.width) {
            total += 1;
            if bright_correct(frame.pixel(x, y)) {
                green += 1;
            }
        }
    }
    if total > 0 && green * 3 > total {
        cut.max(x0 + 8)
    } else {
        x1
    }
}

fn bright_correct(pixel: [u8; 3]) -> bool {
    let [b, g, r] = pixel;
    let g = g as i16;
    let r = r as i16;
    let b = b as i16;
    g > 200 && g > r + 30 && g > b + 40
}

fn glyph_span(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<(usize, usize)> {
    let x0 = x0.min(frame.width);
    let x1 = x1.min(frame.width);
    let y0 = y0.min(frame.height);
    let y1 = y1.min(frame.height);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut lit = vec![false; frame.width];
    for y in y0..y1 {
        for x in x0..x1 {
            if light(frame.pixel(x, y)) {
                lit[x] = true;
            }
        }
    }
    let start = (x0..x1).find(|&x| lit[x])?;
    let end = (x0..x1).rfind(|&x| lit[x])?;
    let pad = 4usize;
    Some((start.saturating_sub(pad).max(x0), (end + pad + 1).min(x1)))
}

fn clusters(frame: &Bgr, band: &Band) -> Vec<(usize, usize)> {
    let gap = (frame.width / 70).max(10);
    let y0 = band.y0.min(frame.height);
    let y1 = band.y1.min(frame.height);
    let x0 = band.x0.min(frame.width);
    let x1 = (band.x1 + 1).min(frame.width);
    if y1 <= y0 || x1 <= x0 {
        return Vec::new();
    }
    let mut lit = vec![false; frame.width];
    for y in y0..y1 {
        for x in x0..x1 {
            if light(frame.pixel(x, y)) {
                lit[x] = true;
            }
        }
    }
    let mut groups = Vec::new();
    let mut start: Option<usize> = None;
    let mut last = 0usize;
    for x in x0..x1 {
        if !lit[x] {
            continue;
        }
        if let Some(begin) = start {
            if x > last + gap {
                groups.push((begin, last));
                start = Some(x);
            }
        } else {
            start = Some(x);
        }
        last = x;
    }
    if let Some(begin) = start {
        groups.push((begin, last));
    }
    groups
}

pub(super) fn clean_option(text: &str) -> String {
    let trimmed = text.trim().trim_start_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '。' | '.' | '，' | ',' | '、' | ':' | '：' | ';' | '；' | '-' | '·')
    });
    let chars: Vec<char> = trimmed.chars().collect();
    if let Some(pos) = chars.iter().position(|ch| matches!(ch, 'A' | 'B' | 'C' | 'D' | 'a' | 'b' | 'c' | 'd')) {
        let rest: String = chars[pos + 1..].iter().collect();
        let next = rest.chars().find(|ch| !ch.is_whitespace());
        if next.is_some_and(|ch| !ch.is_ascii())
            || (next.is_some_and(|ch| ch.is_ascii_digit()) && rest.chars().any(|ch| !ch.is_ascii()))
            || (pos > 0
                && rest.trim().chars().next().is_some_and(|ch| ch.is_ascii_alphabetic())
                && rest.chars().any(|ch| ch.is_ascii_digit() || ch == '-'))
        {
            return strip_option_noise(&normalize_kind_ocr(rest.trim().trim_end_matches("正确")));
        }
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if matches!(first, 'A' | 'B' | 'C' | 'D' | 'a' | 'b' | 'c' | 'd') {
        let rest: String = chars.collect();
        let stripped = rest.trim_start_matches(|ch: char| {
            ch.is_whitespace() || matches!(ch, '.' | '、' | ':' | '：' | ')' | '）')
        });
        if stripped.len() < rest.len() || stripped.chars().next().is_some_and(|ch| !ch.is_ascii()) {
            return strip_option_noise(&normalize_kind_ocr(stripped.trim()));
        }
        if stripped.chars().next().is_some_and(|ch| ch.is_ascii_alphabetic())
            && stripped.chars().any(|ch| ch.is_ascii_digit() || ch == '-')
        {
            return strip_option_noise(&normalize_kind_ocr(stripped.trim()));
        }
        if stripped.chars().next().is_some_and(|ch| ch.is_ascii_digit())
            && stripped.chars().any(|ch| !ch.is_ascii())
        {
            return strip_option_noise(&normalize_kind_ocr(stripped.trim()));
        }
        if stripped.chars().all(|ch| ch.is_ascii_digit()) && !stripped.is_empty() {
            return stripped.to_string();
        }
        if percent_or_number(stripped) {
            return stripped.to_string();
        }
    }
    strip_option_noise(&normalize_kind_ocr(trimmed))
}

fn percent_or_number(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    let body = text.strip_suffix('%').unwrap_or(text);
    !body.is_empty() && body.chars().all(|ch| ch.is_ascii_digit())
}

fn strip_option_noise(text: &str) -> String {
    let mut text = text.trim().trim_start_matches("正确").trim_end_matches("正确").trim().to_string();
    if let Some(index) = text.find("人已选择") {
        text = text[..index].trim_end_matches(|ch: char| ch.is_ascii_digit() || ch.is_whitespace()).to_string();
    }
    text = text.replace("已选择", "");
    let mut text = text.trim().trim_end_matches('_').trim().to_string();
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= 3 {
        let latin_prefix = chars.iter().take_while(|ch| ch.is_ascii_alphabetic()).count();
        if latin_prefix >= 2 && percent_or_number(&chars[latin_prefix..].iter().collect::<String>()) {
            return chars[latin_prefix..].iter().collect();
        }
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= 2 && matches!(chars[0], 'A' | 'B' | 'C' | 'D' | 'a' | 'b' | 'c' | 'd') {
        let rest: String = chars[1..].iter().collect();
        let rest = rest.trim();
        if percent_or_number(rest) {
            return rest.to_string();
        }
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= 2 {
        let last = chars[chars.len() - 1];
        let prev = chars[chars.len() - 2];
        if matches!(last, 'A' | 'B' | 'C' | 'D') && (prev.is_ascii_digit() || !prev.is_ascii()) {
            text = chars[..chars.len() - 1].iter().collect();
        }
    }
    text
}

fn recover_roman(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize, text: &str) -> String {
    if text.is_empty()
        || !text.ends_with('豹')
        || text.chars().last().is_some_and(|ch| ch.is_ascii_alphanumeric() || matches!(ch, 'Ⅰ' | 'Ⅱ' | 'Ⅲ' | 'Ⅳ'))
    {
        return text.to_string();
    }
    let bars = trailing_roman_bars(frame, x0, y0, x1, y1);
    if bars == 0 {
        text.to_string()
    } else {
        format!("{text}{}", "I".repeat(bars.min(3)))
    }
}

fn trailing_roman_bars(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
    let glyphs = option_glyphs(frame, x0, y0, x1, y1);
    let max_bar_w = (frame.width / 280).max(3);
    let last_wide = glyphs.iter().rev().find(|(gx0, gx1, gy0, gy1)| {
        let width = gx1.saturating_sub(*gx0) + 1;
        let height = gy1.saturating_sub(*gy0) + 1;
        width > max_bar_w || height < width.saturating_mul(2)
    });
    let Some((_, last_wide_x1, _, _)) = last_wide else {
        return 0;
    };
    count_stroke_peaks(frame, last_wide_x1 + 1, y0, x1, y1)
}

fn count_stroke_peaks(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> usize {
    let x0 = x0.min(frame.width);
    let x1 = x1.min(frame.width);
    let y0 = y0.min(frame.height);
    let y1 = y1.min(frame.height);
    if x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let mut peaks = 0usize;
    let mut in_stroke = false;
    let mut stroke_w = 0usize;
    let max_bar_w = (frame.width / 220).max(4);
    for x in x0..x1 {
        let lit = (y0..y1).any(|y| light(frame.pixel(x, y)));
        if lit {
            in_stroke = true;
            stroke_w += 1;
        } else if in_stroke {
            if stroke_w > 0 && stroke_w <= max_bar_w {
                peaks += 1;
            } else if stroke_w > max_bar_w {
                return 0;
            }
            in_stroke = false;
            stroke_w = 0;
        }
    }
    if in_stroke {
        if stroke_w > 0 && stroke_w <= max_bar_w {
            peaks += 1;
        } else {
            return 0;
        }
    }
    peaks
}

fn option_glyphs(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<(usize, usize, usize, usize)> {
    let x0 = x0.min(frame.width);
    let x1 = x1.min(frame.width);
    let y0 = y0.min(frame.height);
    let y1 = y1.min(frame.height);
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let gap = 1usize;
    let mut lit = vec![false; frame.width];
    for y in y0..y1 {
        for x in x0..x1 {
            if light(frame.pixel(x, y)) {
                lit[x] = true;
            }
        }
    }
    let mut glyphs = Vec::new();
    let mut start: Option<usize> = None;
    let mut last = 0usize;
    for x in x0..x1 {
        if !lit[x] {
            continue;
        }
        if let Some(begin) = start {
            if x > last + gap {
                glyphs.push(glyph_box(frame, begin, last, y0, y1));
                start = Some(x);
            }
        } else {
            start = Some(x);
        }
        last = x;
    }
    if let Some(begin) = start {
        glyphs.push(glyph_box(frame, begin, last, y0, y1));
    }
    glyphs
}

fn glyph_box(frame: &Bgr, x0: usize, x1: usize, y0: usize, y1: usize) -> (usize, usize, usize, usize) {
    let mut top = y1;
    let mut bottom = y0;
    for y in y0..y1 {
        for x in x0..=x1.min(frame.width.saturating_sub(1)) {
            if light(frame.pixel(x, y)) {
                top = top.min(y);
                bottom = bottom.max(y);
            }
        }
    }
    if top > bottom {
        (x0, x1, y0, y1.saturating_sub(1))
    } else {
        (x0, x1, top, bottom)
    }
}

// Cache only raw OCR, never the selected answer, layout or reveal state.
// Exact byte comparison also catches a single changed digit or punctuation mark.
thread_local! {
    static CROPS: std::cell::RefCell<std::collections::VecDeque<(bool, Bgr, String)>> =
        const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
}

fn cached_ocr(crop: Bgr, option: bool, infer: impl FnOnce(&Bgr) -> Result<String>) -> Result<String> {
    if crop.data.len() > 256 * 1024 {
        return infer(&crop);
    }
    CROPS.with(|cache| {
        let mut entries = cache.borrow_mut();
        if let Some(i) = entries.iter().position(|(kind, image, _)| {
            *kind == option && image.width == crop.width && image.height == crop.height
                && image.data == crop.data
        }) {
            let entry = entries.remove(i).unwrap();
            let text = entry.2.clone();
            entries.push_front(entry);
            return Ok(text);
        }
        let text = infer(&crop)?;
        if entries.len() >= 24 {
            entries.pop_back();
        }
        entries.push_front((option, crop, text.clone()));
        Ok(text)
    })
}

fn ocr_option_rect(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Result<String> {
    let x0 = x0.min(frame.width);
    let y0 = y0.min(frame.height);
    let x1 = x1.min(frame.width);
    let y1 = y1.min(frame.height);
    if x1 <= x0 || y1 <= y0 {
        return Ok(String::new());
    }
    let crop = frame.crop(x0, y0, x1 - x0, y1 - y0);
    if crop.width < 8 || crop.height < 6 {
        return Ok(String::new());
    }
    cached_ocr(crop, true, |image| {
        let plain = predict(image)?.0;
        let padded = predict(&pad_crop(image))?.0;
        Ok(pick_option_ocr(&plain, &padded))
    })
}

fn pick_option_ocr(plain: &str, padded: &str) -> String {
    let left = clean_option(plain);
    let right = clean_option(padded);
    if left.is_empty() {
        return padded.to_string();
    }
    if right.is_empty() {
        return plain.to_string();
    }
    let left_latin = left.chars().filter(|ch| ch.is_ascii_alphabetic()).count();
    let right_latin = right.chars().filter(|ch| ch.is_ascii_alphabetic()).count();
    let mixed = left.chars().any(|ch| !ch.is_ascii()) || right.chars().any(|ch| !ch.is_ascii());
    if mixed && left_latin != right_latin {
        return if left_latin < right_latin {
            plain.to_string()
        } else {
            padded.to_string()
        };
    }
    if right.starts_with(&left) && right.chars().count() > left.chars().count() {
        return plain.to_string();
    }
    if left.starts_with(&right) && left.chars().count() > right.chars().count() {
        return padded.to_string();
    }
    if left_latin > right_latin {
        padded.to_string()
    } else {
        plain.to_string()
    }
}

fn pad_crop(crop: &Bgr) -> Bgr {
    let pad = 10usize;
    let mut padded = Bgr::zeros(crop.width + pad * 2, crop.height + pad * 2);
    let fill = crop.pixel(0, 0);
    padded.fill_rect(0, 0, padded.width, padded.height, fill);
    padded.blit(crop, pad, pad);
    padded
}

fn ocr_rect(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Result<String> {
    let x0 = x0.saturating_sub(2);
    let y0 = y0.saturating_sub(1);
    let x1 = (x1 + 2).min(frame.width);
    let y1 = (y1 + 1).min(frame.height);
    if x1 <= x0 || y1 <= y0 {
        return Ok(String::new());
    }
    let crop = frame.crop(x0, y0, x1 - x0, y1 - y0);
    if crop.width < 8 || crop.height < 6 {
        return Ok(String::new());
    }
    cached_ocr(crop, false, |image| Ok(predict(image)?.0))
}

#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn reuse_only_identical_pixels_dimensions_and_mode() {
        let image = Bgr::new(2, 1, vec![0; 6]).unwrap();
        let read = |s: &str| Ok(s.to_owned());
        cached_ocr(image.clone(), false, |_| read("A")).unwrap();
        assert_eq!(cached_ocr(image.clone(), false, |_| panic!()).unwrap(), "A");
        assert_eq!(cached_ocr(image.clone(), true, |_| read("B")).unwrap(), "B");
        let rotated = Bgr::new(1, 2, image.data.clone()).unwrap();
        assert_eq!(cached_ocr(rotated, false, |_| read("C")).unwrap(), "C");
        let mut changed = image;
        changed.data[5] = 1;
        assert_eq!(cached_ocr(changed, false, |_| read("D")).unwrap(), "D");
    }

    #[test]
    #[ignore = "manual timing with local OCR model"]
    fn repeat_frame_timing() {
        let frame = load_bgr(&crate::paths::sample_path(&project_root(), "quiz.png")).unwrap();
        crate::ocr::warmup().unwrap();
        let mut timings = [Vec::new(), Vec::new()];
        for _ in 0..5 {
            CROPS.with(|cache| cache.borrow_mut().clear());
            let mut previous = None;
            for samples in &mut timings {
                let start = Instant::now();
                let hit = recognize(&frame, &[]).unwrap();
                samples.push(start.elapsed().as_micros());
                let current = (hit.ocr_question, hit.options, hit.clicks, hit.revealed);
                if let Some(first) = previous.replace(current.clone()) {
                    assert_eq!(first, current);
                }
            }
        }
        for samples in &mut timings { samples.sort_unstable(); }
        eprintln!("median microseconds: cold={} repeat={}", timings[0][2], timings[1][2]);
    }
}
