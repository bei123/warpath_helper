use crate::control::{self, stop_requested};
use crate::frame::{Bgr, load_bgr, save_png};
use crate::host::{self, Host};
use crate::ocr::predict;
use crate::paths::project_root;
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BANK_URL: &str = "https://i.dmzgame.com/warpath/wiki/json/db-dati.json";
const LEARNED_URLS: &[&str] = &[
    "https://relay.2000gallery.art/warpath/learned",
    "https://warpath-quiz-bank.zhibei66.workers.dev/learned",
];
const LEARNED_TOKEN: &str = "a5cc88b80592ec1739dc074a956288f20734160c94a666f8f772094d5ea52edb";

#[derive(Clone, Debug)]
pub struct QuizItem {
    pub id: i64,
    pub version: String,
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct QuizHit {
    pub id: i64,
    pub version: String,
    pub question: String,
    pub answer: String,
    pub score: f32,
    pub choice: Option<String>,
    pub options: Vec<String>,
    pub ocr_question: String,
    pub revealed: bool,
    #[serde(skip)]
    pub clicks: Vec<(i32, i32)>,
}

pub struct QuizArgs {
    pub once: bool,
    pub watch: bool,
    pub click: bool,
    pub image: Option<PathBuf>,
    pub search: Option<String>,
    pub update: bool,
}

pub fn run(args: QuizArgs) -> Result<()> {
    control::watch_ui_stdin();
    if args.once || args.watch {
        control::claim_quiz_instance()?;
        control::claim_game_instance()?;
    }
    let mut bank = load_bank(args.update)?;
    if args.search.is_none() && args.image.is_none() && !args.once && !args.watch {
        return Ok(());
    }
    if let Some(keyword) = args.search.as_deref() {
        let hits = search(&bank, keyword);
        if hits.is_empty() {
            crate::logln!("没有匹配：{keyword}");
        }
        for item in hits {
            crate::logln!("[{}] {}", item.id, item.question);
            crate::logln!("    答案：{}", item.answer);
            emit(&QuizHit {
                id: item.id,
                version: item.version.clone(),
                question: item.question.clone(),
                answer: item.answer.clone(),
                score: 1.0,
                choice: None,
                options: Vec::new(),
                ocr_question: String::new(),
                revealed: false,
                clicks: Vec::new(),
            });
        }
        return Ok(());
    }
    if let Some(path) = &args.image {
        let frame = load_bgr(path)?;
        let hit = recognize(&frame, &bank)?;
        record_miss(&frame, &hit);
        if hit.revealed && !hit.answer.is_empty() {
            remember_answer(&mut bank, &hit.ocr_question, &hit.answer, false);
            finish_miss(&frame, &hit);
        }
        report(&hit);
        return Ok(());
    }
    host::init_dpi();
    crate::ocr::warmup()?;
    let hwnd = crate::background::locate_game()?;
    let mut host = Host::new(hwnd)?;
    host.background = Some(crate::background::BackgroundWindow::new(hwnd)?);
    if args.click {
        host::ensure_click_access(hwnd)?;
        crate::logln!("开始识别联盟竞答，匹配后会点击选项。按住 F10 或在界面中停止");
    } else {
        crate::logln!("开始识别联盟竞答，按住 F10 或在界面中停止");
    }
    let mut previous = String::new();
    let mut clicked = String::new();
    let mut learned = String::new();
    let mut cache: Option<QuizHit> = None;
    let mut stable_text = String::new();
    let mut stable_count = 0u8;
    let mut last_stamp = 0u64;
    let mut last_ok = false;
    let mut last_attempt = Instant::now() - Duration::from_secs(1);
    let mut last_note = String::new();
    loop {
        if stop_requested() || f10_held() {
            crate::logln!("已停止");
            return Ok(());
        }
        let started = Instant::now();
        match host.capture_latest() {
            Ok(frame) => {
                if quiz_frame_ready(&frame) {
                    if let Some(choice) = scan_reveal_choice(&frame) {
                        if let Some(hit) = reveal_hit(cache.as_ref(), &choice) {
                            if hit.ocr_question != learned && usable_answer(&hit.answer) {
                                learned = hit.ocr_question.clone();
                                remember_answer(&mut bank, &hit.ocr_question, &hit.answer, true);
                                finish_miss(&frame, &hit);
                                report(&hit);
                                crate::logln!("揭晓记录用时 {} ms", started.elapsed().as_millis());
                            }
                        }
                    }
                }
                let stamp = region_stamp(&frame);
                let waiting_reveal = cache.as_ref().is_some_and(|hit| !hit.ocr_question.is_empty() && hit.ocr_question != learned);
                let waiting_stable = args.watch && stable_count < 2;
                if args.watch && !waiting_reveal && !waiting_stable && stamp == last_stamp && (last_ok || last_attempt.elapsed() < Duration::from_millis(180)) {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                last_stamp = stamp;
                last_attempt = Instant::now();
                match recognize(&frame, &bank) {
                    Ok(hit) => {
                        if question_formed(&hit.ocr_question) {
                            if similarity(&stable_text, &hit.ocr_question) >= 0.78 {
                                stable_count = stable_count.saturating_add(1);
                            } else {
                                stable_text = hit.ocr_question.clone();
                                stable_count = 1;
                            }
                        } else {
                            stable_count = 0;
                        }
                        let ready = !args.watch || stable_count >= 2;
                        let key = format!("{}|{}", hit.ocr_question, hit.choice.as_deref().unwrap_or(""));
                        let mut clicked_now = false;
                        if ready && args.click && !hit.revealed && key != clicked && !hit.ocr_question.is_empty() {
                            match click_hit(&host, &frame, &hit) {
                                Ok(true) => {
                                    clicked = key.clone();
                                    clicked_now = true;
                                    last_ok = true;
                                }
                                Ok(false) => last_ok = false,
                                Err(err) => {
                                    last_ok = false;
                                    if !args.watch {
                                        return Err(err);
                                    }
                                    note(&mut last_note, &format!("点击失败：{err}"));
                                }
                            }
                        } else {
                            last_ok = hit.choice.is_some();
                        }
                        if ready && question_formed(&hit.ocr_question) && keep_cache(cache.as_ref(), &hit) {
                            cache = Some(hit.clone());
                        }
                        if ready && hit.revealed && usable_answer(&hit.answer) && hit.ocr_question != learned {
                            learned = hit.ocr_question.clone();
                            let answer = reveal_answer(cache.as_ref(), &hit);
                            remember_answer(&mut bank, &hit.ocr_question, &answer, true);
                            finish_miss(&frame, &hit);
                        }
                        if ready && key != previous && question_formed(&hit.ocr_question) {
                            previous = key;
                            if hit.answer.is_empty() {
                                record_miss(&frame, &hit);
                            }
                            report(&hit);
                            if clicked_now {
                                crate::logln!("本轮用时 {} ms", started.elapsed().as_millis());
                            }
                        } else if !args.watch && hit.ocr_question.is_empty() {
                            crate::logln!("画面上没有读到题目");
                        }
                    }
                    Err(err) => {
                        last_ok = false;
                        if !args.watch {
                            return Err(err);
                        }
                        note(&mut last_note, &err.to_string());
                    }
                }
            }
            Err(err) => {
                last_ok = false;
                if !args.watch {
                    return Err(err);
                }
                note(&mut last_note, &format!("截图失败：{err}"));
            }
        }
        if !args.watch {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn note(last: &mut String, text: &str) {
    if last != text {
        crate::logln!("{text}");
        *last = text.to_string();
    }
}

fn region_stamp(frame: &Bgr) -> u64 {
    let y0 = frame.height * 50 / 100;
    let x0 = frame.width * 30 / 100;
    let x1 = frame.width * 90 / 100;
    let mut hash = 0xcbf29ce484222325u64;
    let mut y = y0;
    while y < frame.height {
        let mut x = x0;
        while x < x1.min(frame.width) {
            let pixel = frame.pixel(x, y);
            hash ^= pixel[0] as u64 | ((pixel[1] as u64) << 8) | ((pixel[2] as u64) << 16);
            hash = hash.wrapping_mul(0x100000001b3);
            x += 4;
        }
        y += 3;
    }
    hash
}

fn click_hit(host: &Host, frame: &Bgr, hit: &QuizHit) -> Result<bool> {
    let Some(choice) = hit.choice.as_deref() else {
        if !hit.answer.is_empty() {
            crate::logln!("已匹配答案，但没有对应到选项，未点击");
        }
        return Ok(false);
    };
    let index = match choice {
        "A" => 0,
        "B" => 1,
        "C" => 2,
        "D" => 3,
        _ => return Ok(false),
    };
    let Some(&(x, y)) = hit.clicks.get(index) else {
        crate::logln!("没有找到选项 {choice} 的点击位置");
        return Ok(false);
    };
    let live = host.geometry().unwrap_or(host.bounds);
    let bounds_w = live[2].max(1);
    let bounds_h = live[3].max(1);
    let click_x = x * bounds_w / frame.width.max(1) as i32;
    let click_y = y * bounds_h / frame.height.max(1) as i32;
    let selected_now = |shot: &Bgr| {
        let check_x = x * shot.width.max(1) as i32 / frame.width.max(1) as i32;
        let check_y = y * shot.height.max(1) as i32 / frame.height.max(1) as i32;
        option_selected(shot, check_x, check_y)
    };
    if selected_now(frame) {
        crate::logln!("已点击选项 {choice}");
        return Ok(true);
    }
    host::activate_window(host.hwnd)?;
    for attempt in 1..=3 {
        if attempt > 1 {
            if let Ok(before) = host.capture_latest() {
                if selected_now(&before) {
                    crate::logln!("已点击选项 {choice}");
                    return Ok(true);
                }
            }
        }
        host.click_client_fast(click_x, click_y)?;
        if wait_option_selected(host, &selected_now) {
            crate::logln!("已点击选项 {choice}");
            return Ok(true);
        }
        crate::logln!("选项 {choice} 尚未选中，重试 {attempt}");
    }
    Ok(false)
}

fn wait_option_selected(host: &Host, selected_now: &impl Fn(&Bgr) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_millis(320);
    loop {
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            return false;
        }
        let slice = remain.min(Duration::from_millis(40)).as_millis().max(1) as u64;
        if let Ok(after) = host.capture_timeout(slice) {
            if selected_now(&after) {
                return true;
            }
        }
    }
}

pub fn option_selected(frame: &Bgr, x: i32, y: i32) -> bool {
    let max_dy = (frame.height as i32 * 5 / 100).clamp(18, 56);
    let min_run = (frame.width * 10 / 100).max(48);
    gold_run_near(frame, x, y, -1, max_dy, min_run) || gold_run_near(frame, x, y, 1, max_dy, min_run)
}

fn gold_run_near(frame: &Bgr, x: i32, y: i32, dir: i32, max_dy: i32, min_run: usize) -> bool {
    for dy in 0..=max_dy {
        let yy = y + dir * dy;
        if yy < 0 || yy >= frame.height as i32 {
            break;
        }
        if gold_run_through(frame, x, yy as usize, min_run) {
            return true;
        }
    }
    false
}

fn gold_run_through(frame: &Bgr, x: i32, y: usize, min_run: usize) -> bool {
    if y >= frame.height || frame.width == 0 {
        return false;
    }
    let mut run = 0usize;
    let mut best = 0usize;
    let mut best_x0 = 0usize;
    let mut best_x1 = 0usize;
    let mut run_x0 = 0usize;
    let mut gap = 0usize;
    for xx in 0..frame.width {
        if gold_border(frame.pixel(xx, y)) {
            if run == 0 {
                run_x0 = xx;
            }
            run += 1;
            gap = 0;
        } else if run > 0 && gap < 2 {
            gap += 1;
            run += 1;
        } else {
            if run > best {
                best = run;
                best_x0 = run_x0;
                best_x1 = xx.saturating_sub(gap + 1);
            }
            run = 0;
            gap = 0;
        }
    }
    if run > best {
        best = run;
        best_x0 = run_x0;
        best_x1 = frame.width.saturating_sub(1);
    }
    if best < min_run {
        return false;
    }
    let click_x = x.clamp(0, frame.width.saturating_sub(1) as i32) as usize;
    click_x + 12 >= best_x0 && click_x <= best_x1 + 12
}

fn gold_border(pixel: [u8; 3]) -> bool {
    let [b, g, r] = pixel;
    let r = r as i16;
    let g = g as i16;
    let b = b as i16;
    r > 160 && g > 120 && r > b + 30 && g > b + 10
}

fn record_miss(frame: &Bgr, hit: &QuizHit) {
    if !question_formed(&hit.ocr_question) || (!hit.answer.is_empty() && !hit.revealed) {
        return;
    }
    let dir = project_root().join("quiz_misses");
    if std::fs::create_dir_all(&dir).is_err() {
        crate::logln!("题库未命中，但无法创建截图目录");
        return;
    }
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
    let png = dir.join(format!("miss_{stamp}.png"));
    let txt = dir.join(format!("miss_{stamp}.txt"));
    match save_png(frame, &png) {
        Ok(()) => {
            let body = miss_text(hit);
            let _ = std::fs::write(&txt, body);
            crate::logln!("题库未命中，已截图 {}", png.display());
        }
        Err(err) => crate::logln!("题库未命中，截图失败：{err}"),
    }
}

fn miss_text(hit: &QuizHit) -> String {
    let mut body = format!(
        "题目：{}\n选项：{}\n",
        hit.ocr_question,
        hit.options.join(" | ")
    );
    if hit.revealed && !hit.answer.is_empty() {
        body.push_str(&format!(
            "揭晓答案：{}\n选项：{}\n",
            hit.answer,
            hit.choice.as_deref().unwrap_or("")
        ));
    }
    body
}

fn reveal_hit(cache: Option<&QuizHit>, choice: &str) -> Option<QuizHit> {
    let cache = cache?;
    if !question_formed(&cache.ocr_question) {
        return None;
    }
    let index = ["A", "B", "C", "D"].iter().position(|label| *label == choice)?;
    let answer = cache
        .options
        .get(index)
        .map(|text| clean_answer(text))
        .filter(|text| usable_answer(text))
        .or_else(|| {
            if cache.choice.as_deref() == Some(choice) {
                let cleaned = clean_answer(&cache.answer);
                usable_answer(&cleaned).then_some(cleaned)
            } else {
                None
            }
        })?;
    let mut hit = cache.clone();
    hit.answer = answer;
    hit.choice = Some(choice.to_string());
    hit.revealed = true;
    Some(hit)
}

fn reveal_answer(cache: Option<&QuizHit>, hit: &QuizHit) -> String {
    if let Some(choice) = hit.choice.as_deref() {
        if let Some(revealed) = reveal_hit(cache, choice) {
            return revealed.answer;
        }
    }
    clean_answer(&hit.answer)
}

fn finish_miss(frame: &Bgr, hit: &QuizHit) {
    let dir = project_root().join("quiz_misses");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
    let txt = dir.join(format!("learned_{stamp}.txt"));
    let png = dir.join(format!("learned_{stamp}.png"));
    let _ = std::fs::write(&txt, miss_text(hit));
    let _ = save_png(frame, &png);
    crate::logln!("已记录揭晓答案：{}（选项 {}）", hit.answer, hit.choice.as_deref().unwrap_or("?"));
}

fn remember_answer(bank: &mut Vec<QuizItem>, question: &str, answer: &str, upload_async: bool) {
    let answer = clean_answer(answer);
    if !question_formed(question) || !usable_answer(&answer) {
        return;
    }
    if let Some((index, score)) = best_bank_match(bank, question) {
        if score >= 0.82 {
            if !should_replace_answer(&bank[index].answer, &answer) {
                return;
            }
            bank[index].answer = answer.clone();
            bank[index].version = "learned".into();
            write_bank(bank);
            upload_learned(question, &answer, upload_async);
            crate::logln!("已用揭晓答案更新题库");
            return;
        }
    }
    let id = bank.iter().map(|item| item.id).max().unwrap_or(0) + 1;
    bank.push(QuizItem {
        id,
        version: "learned".into(),
        question: question.to_string(),
        answer: answer.clone(),
    });
    write_bank(bank);
    upload_learned(question, &answer, upload_async);
    crate::logln!("已把揭晓答案写入题库");
}

fn merge_learned(bank: &mut Vec<QuizItem>, incoming: &[QuizItem]) -> usize {
    let mut changed = 0;
    for item in incoming {
        let question = item.question.trim();
        let answer = clean_answer(&item.answer);
        if !question_formed(question) || !usable_answer(&answer) {
            continue;
        }
        if let Some((index, score)) = best_bank_match(bank, question) {
            if score >= 0.82 {
                if should_replace_answer(&bank[index].answer, &answer) {
                    bank[index].answer = answer;
                    bank[index].version = "learned".into();
                    changed += 1;
                }
                continue;
            }
        }
        let id = bank.iter().map(|entry| entry.id).max().unwrap_or(0) + 1;
        bank.push(QuizItem {
            id,
            version: "learned".into(),
            question: question.to_string(),
            answer,
        });
        changed += 1;
    }
    changed
}

fn best_bank_match(bank: &[QuizItem], question: &str) -> Option<(usize, f32)> {
    bank.iter()
        .enumerate()
        .map(|(index, item)| (index, similarity(&item.question, question)))
        .max_by(|left, right| left.1.partial_cmp(&right.1).unwrap_or(std::cmp::Ordering::Equal))
}

fn write_bank(bank: &[QuizItem]) {
    if cfg!(test) {
        return;
    }
    let _ = write_bank_file(&bank_path(), bank);
}

fn report(hit: &QuizHit) {
    if hit.answer.is_empty() {
        crate::logln!("识别到题目，但题库没有足够接近的匹配");
        crate::logln!("画面文字：{}", hit.ocr_question);
    } else if hit.revealed {
        crate::logln!("倒计时结束，揭晓答案：{}（选项 {}）", hit.answer, hit.choice.as_deref().unwrap_or("?"));
        crate::logln!("题目：{}", hit.ocr_question);
    } else if let Some(choice) = &hit.choice {
        crate::logln!("答案：{}（选项 {choice}）", hit.answer);
        crate::logln!("题目：{}", hit.question);
    } else {
        crate::logln!("答案：{}（未能对应到 A/B/C/D）", hit.answer);
        crate::logln!("题目：{}", hit.question);
    }
    emit(hit);
}

fn emit(hit: &QuizHit) {
    if let Ok(text) = serde_json::to_string(hit) {
        crate::logln!("QUIZ {text}");
    }
}

pub fn load_bank(update: bool) -> Result<Vec<QuizItem>> {
    let path = bank_path();
    let local = read_bank(&path);
    let mut bank = if update || local.is_none() {
        match download_bank() {
            Ok(items) => {
                crate::logln!("已更新题库 {} 条", items.len());
                items
            }
            Err(err) => {
                if let Some(items) = local.clone() {
                    crate::logln!("题库下载失败，改用本地缓存：{err}");
                    items
                } else {
                    return Err(err);
                }
            }
        }
    } else {
        local.clone().unwrap_or_default()
    };
    if let Some(local_items) = local.as_ref() {
        let learned: Vec<QuizItem> = local_items
            .iter()
            .filter(|item| item.version == "learned")
            .cloned()
            .collect();
        merge_learned(&mut bank, &learned);
    }
    match fetch_learned() {
        Ok(remote) => {
            let changed = merge_learned(&mut bank, &remote);
            if changed > 0 {
                crate::logln!("已同步共享题库，更新 {changed} 条");
            } else {
                crate::logln!("共享题库已是最新，{} 条", remote.len());
            }
        }
        Err(err) => crate::logln!("共享题库同步失败，继续使用本地题库：{err}"),
    }
    if !cfg!(test) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        write_bank_file(&path, &bank)?;
    }
    crate::logln!("题库 {} 条：{}", bank.len(), path.display());
    Ok(bank)
}

fn bank_path() -> PathBuf {
    project_root().join("quiz_bank.json")
}

fn read_bank(path: &Path) -> Option<Vec<QuizItem>> {
    let bytes = std::fs::read(path).ok()?;
    parse_bank(&bytes).ok().filter(|items| !items.is_empty())
}

fn download_bank() -> Result<Vec<QuizItem>> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let client = http_client(30)?;
        let bytes = client.get(BANK_URL).send().await?.error_for_status()?.bytes().await?;
        parse_bank(&maybe_gunzip(&bytes)?).context("题库不是有效 JSON")
    })
}

fn fetch_learned() -> Result<Vec<QuizItem>> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let client = http_client(8)?;
        let mut last_err = None;
        for url in LEARNED_URLS {
            match client.get(*url).send().await {
                Ok(response) => match response.error_for_status() {
                    Ok(ok) => {
                        let bytes = ok.bytes().await?;
                        return parse_bank_items(&bytes, true).context("共享题库不是有效 JSON");
                    }
                    Err(err) => last_err = Some(err.into()),
                },
                Err(err) => last_err = Some(err.into()),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("共享题库地址为空")))
    })
}

fn upload_learned(question: &str, answer: &str, upload_async: bool) {
    if cfg!(test) {
        return;
    }
    let question = question.trim().to_string();
    let answer = answer.trim().to_string();
    if question.is_empty() || answer.is_empty() {
        return;
    }
    let job = move || {
        let result = (|| -> Result<()> {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
            runtime.block_on(async {
                let client = http_client(8)?;
                let mut last_err = None;
                for url in LEARNED_URLS {
                    match client
                        .post(*url)
                        .bearer_auth(LEARNED_TOKEN)
                        .json(&json!({ "question": question, "answer": answer }))
                        .send()
                        .await
                    {
                        Ok(response) => match response.error_for_status() {
                            Ok(_) => return Ok(()),
                            Err(err) => last_err = Some(err.into()),
                        },
                        Err(err) => last_err = Some(err.into()),
                    }
                }
                Err(last_err.unwrap_or_else(|| anyhow::anyhow!("共享题库地址为空")))
            })
        })();
        match result {
            Ok(()) => crate::logln!("已上传共享题库"),
            Err(err) => crate::logln!("共享题库上传失败：{err}"),
        }
    };
    if upload_async {
        std::thread::spawn(job);
    } else {
        job();
    }
}

fn http_client(timeout_secs: u64) -> Result<reqwest::Client> {
    let insecure = std::env::var("WARPATH_SSL_VERIFY")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"))
        .unwrap_or(false);
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .danger_accept_invalid_certs(insecure)
        .user_agent("warpath_helper")
        .build()?)
}

fn write_bank_file(path: &Path, bank: &[QuizItem]) -> Result<()> {
    let value = json!(
        bank.iter()
            .map(|item| json!({
                "id": item.id,
                "version": item.version,
                "question": item.question,
                "answer": item.answer,
            }))
            .collect::<Vec<_>>()
    );
    std::fs::write(path, serde_json::to_vec(&value)?)?;
    Ok(())
}

fn maybe_gunzip(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut decoder = flate2::read::GzDecoder::new(bytes);
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut decoder, &mut out).context("题库 gzip 解压失败")?;
        return Ok(out);
    }
    Ok(bytes.to_vec())
}

fn decode_bank_answer(answer: String) -> String {
    let Ok(serial) = answer.parse::<i64>() else {
        return answer;
    };
    excel_date_text(serial).unwrap_or(answer)
}

fn excel_date_text(serial: i64) -> Option<String> {
    if !(10_000..=80_000).contains(&serial) {
        return None;
    }
    let epoch = chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?;
    let date = epoch.checked_add_signed(chrono::Duration::days(serial))?;
    let year = chrono::Datelike::year(&date);
    if !(1900..=2100).contains(&year) {
        return None;
    }
    let month = chrono::Datelike::month(&date);
    let day = chrono::Datelike::day(&date);
    if day == 1 {
        Some(format!("{year}年{month}月"))
    } else {
        Some(format!("{year}年{month}月{day}日"))
    }
}

fn parse_bank(bytes: &[u8]) -> Result<Vec<QuizItem>> {
    parse_bank_items(bytes, false)
}

fn parse_bank_items(bytes: &[u8], allow_empty: bool) -> Result<Vec<QuizItem>> {
    let value: Value = serde_json::from_slice(bytes)?;
    let rows = value.as_array().context("题库顶层不是数组")?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(question) = row.get("question").and_then(Value::as_str) else {
            continue;
        };
        if question.is_empty() {
            continue;
        }
        let answer = match row.get("answer") {
            Some(Value::String(text)) => decode_bank_answer(text.clone()),
            Some(other) => decode_bank_answer(other.to_string().trim_matches('"').to_string()),
            None => String::new(),
        };
        items.push(QuizItem {
            id: row.get("id").and_then(Value::as_i64).unwrap_or(0),
            version: row.get("version").and_then(Value::as_str).unwrap_or("").to_string(),
            question: question.to_string(),
            answer,
        });
    }
    if items.is_empty() && !allow_empty {
        bail!("题库为空");
    }
    Ok(items)
}

pub fn search<'a>(bank: &'a [QuizItem], keyword: &str) -> Vec<&'a QuizItem> {
    let key = normalize(keyword);
    if key.is_empty() {
        return bank.iter().take(10).collect();
    }
    bank.iter()
        .filter(|item| normalize(&item.question).contains(&key) || normalize(&item.answer).contains(&key))
        .collect()
}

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
        (item.id, item.version.clone(), item.question.clone(), item.answer.clone(), score)
    } else {
        (0, String::new(), String::new(), String::new(), 0.0)
    };
    let mut choice = if answer.is_empty() {
        None
    } else {
        best_choice(&answer, &screen.options)
    };
    if answer.is_empty() {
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
        if best.as_ref().is_none_or(|(_, prev)| score > *prev) {
            best = Some((item, score));
        }
    }
    best.filter(|(_, score)| *score >= 0.55)
}

fn best_choice(answer: &str, options: &[String]) -> Option<String> {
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

fn read_screen(frame: &Bgr, tight: bool) -> Result<ScreenRead> {
    let Some((question_band, row_a, row_b)) = quiz_layout(frame, tight) else {
        bail!("没有识别到竞答题目区域");
    };
    let (row_a, row_b) = align_option_rows(&row_a, &row_b);
    let question = clean_question(&ocr_widest_cluster(frame, &question_band)?);
    let (mut options, mut clicks) = split_row(frame, &row_a)?;
    let (row_options, row_clicks) = split_row(frame, &row_b)?;
    options.extend(row_options);
    clicks.extend(row_clicks);
    let filled = options.iter().filter(|option| option.chars().count() >= 1).count();
    if question.chars().count() < 6 || filled < 3 || !looks_like_quiz(&question, &options) {
        bail!("没有识别到竞答题目区域");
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

fn quiz_frame_ready(frame: &Bgr) -> bool {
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

fn question_formed(text: &str) -> bool {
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

fn usable_answer(text: &str) -> bool {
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
    true
}

fn clean_answer(text: &str) -> String {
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

fn should_replace_answer(old: &str, new: &str) -> bool {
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
    hit.options.iter().filter(|option| usable_answer(option)).count()
}

fn keep_cache(cache: Option<&QuizHit>, hit: &QuizHit) -> bool {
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
    let left_fallback = (((band.x0 + mid) / 2) as i32, y);
    let right_fallback = (((mid + band.x1) / 2) as i32, y);
    Ok((
        vec![
            read_option(frame, band.x0, band.y0, mid, band.y1)?,
            read_option(frame, mid, band.y0, band.x1 + 1, band.y1)?,
        ],
        vec![
            option_card_click(frame, band.x0, mid, band.y0, band.y1, left_fallback),
            option_card_click(frame, mid, band.x1 + 1, band.y0, band.y1, right_fallback),
        ],
    ))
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

fn read_option(frame: &Bgr, x0: usize, y0: usize, x1: usize, y1: usize) -> Result<String> {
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

fn clean_option(text: &str) -> String {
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
    }
    strip_option_noise(&normalize_kind_ocr(trimmed))
}

fn strip_option_noise(text: &str) -> String {
    let mut text = text.trim().trim_start_matches("正确").trim_end_matches("正确").trim().to_string();
    if let Some(index) = text.find("人已选择") {
        text = text[..index].trim_end_matches(|ch: char| ch.is_ascii_digit() || ch.is_whitespace()).to_string();
    }
    text = text.replace("已选择", "");
    let mut text = text.trim().to_string();
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= 3 {
        let latin_prefix = chars.iter().take_while(|ch| ch.is_ascii_alphabetic()).count();
        if latin_prefix >= 2 && chars[latin_prefix..].iter().all(|ch| ch.is_ascii_digit()) {
            return chars[latin_prefix..].iter().collect();
        }
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() >= 2 && matches!(chars[0], 'A' | 'B' | 'C' | 'D' | 'a' | 'b' | 'c' | 'd') {
        let rest: String = chars[1..].iter().collect();
        let rest = rest.trim();
        if !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit()) {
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
    let plain = predict(&crop)?.0;
    let padded = predict(&pad_crop(&crop))?.0;
    Ok(pick_option_ocr(&plain, &padded))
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
    Ok(predict(&crop)?.0)
}

fn f10_held() -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(121) as u16 & 0x8000 != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bank() -> Vec<QuizItem> {
        vec![
            QuizItem {
                id: 1,
                version: "all".into(),
                question: "第二次世界大战中，中国的抗日战争中“卢沟桥事变”爆发于哪一年？".into(),
                answer: "1937年".into(),
            },
            QuizItem {
                id: 4,
                version: "all".into(),
                question: "第二次世界大战时期，德国试图进攻英国时的计划是：".into(),
                answer: "海狮计划".into(),
            },
            QuizItem {
                id: 280,
                version: "cn".into(),
                question: "空降猎兵活动开放期间，拥有开启活动权限的是？".into(),
                answer: "联盟官员或盟主".into(),
            },
        ]
    }

    #[test]
    fn search_matches_question_or_answer() {
        let bank = sample_bank();
        assert_eq!(search(&bank, "卢沟桥").len(), 1);
        assert_eq!(search(&bank, "海狮").len(), 1);
        assert_eq!(search(&bank, "1937").len(), 1);
        assert!(search(&bank, "不存在的词").is_empty());
    }

    #[test]
    fn numeric_answer_becomes_text() {
        let items = parse_bank("[{\"id\":11,\"version\":\"all\",\"question\":\"第二次世界大战时，德国的投降时间是：\",\"answer\":16558},{\"id\":195,\"version\":\"all\",\"question\":\"倍率？\",\"answer\":3.5},{\"id\":298,\"version\":\"all\",\"question\":\"黄金？\",\"answer\":145000},{\"id\":158,\"version\":\"all\",\"question\":\"等级？\",\"answer\":20}]".as_bytes()).unwrap();
        assert_eq!(items[0].answer, "1945年5月");
        assert_eq!(items[1].answer, "3.5");
        assert_eq!(items[2].answer, "145000");
        assert_eq!(items[3].answer, "20");
    }

    #[test]
    fn choice_follows_answer_text() {
        let options = vec!["所有人".into(), "游戏管理员".into(), "联盟官员或盟主".into(), "城市官员".into()];
        assert_eq!(best_choice("联盟官员或盟主", &options).as_deref(), Some("C"));
        let reputation = vec![
            "所有上阵部队移动速度提升2.5%".into(),
            "所有上阵部队耐久提升2.5%".into(),
            "所有上阵部队耐久提升5%".into(),
            "所有上阵部队移动速度提升5%".into(),
        ];
        assert_eq!(best_choice("所有上阵部队移动速度提升5%", &reputation).as_deref(), Some("D"));
        let truncated = vec![
            "所有上阵部队移动".into(),
            "所有上阵部队耐久".into(),
            "所有上阵部队耐久提升5%".into(),
            "所有上阵部队移动速度提升5%".into(),
        ];
        assert_eq!(best_choice("所有上阵部队移动速度提升5%", &truncated).as_deref(), Some("D"));
    }

    #[test]
    fn alphanumeric_options_keep_letters() {
        assert_eq!(clean_option("M1A1"), "M1A1");
        assert_eq!(clean_option("www720"), "720");
        assert_eq!(clean_option("A M1A1"), "M1A1");
        assert_eq!(clean_option("AM1A1"), "M1A1");
        assert_eq!(clean_option("B T-72"), "T-72");
        assert_eq!(clean_option("BT-72"), "T-72");
        assert_eq!(clean_option("T-72"), "T-72");
        assert_eq!(clean_option("C豹I"), "豹I");
        assert_eq!(clean_option("D 豹II"), "豹II");
        assert_eq!(clean_option("B-1"), "B-1");
        assert_eq!(clean_option("号号号C仅盟主"), "仅盟主");
        assert_eq!(clean_option("D翼主、副盟主和官正确"), "翼主、副盟主和官");
        assert_eq!(clean_option("A5种"), "5种");
        assert_eq!(clean_option("B6种"), "6种");
        assert_eq!(clean_option("D8种"), "8种");
        assert_eq!(clean_option("3中"), "3种");
        assert_eq!(clean_option("C3中"), "3种");
        assert_eq!(clean_option("A1945年4月"), "1945年4月");
        assert_eq!(clean_option("D1945年5月"), "1945年5月");
        assert_eq!(clean_option("号号号C1天"), "1天");
        assert_eq!(clean_option("号C1945年9月"), "1945年9月");
        assert_eq!(clean_option("B-1"), "B-1");
        assert_eq!(clean_option("A9"), "9");
        assert_eq!(clean_option("B6"), "6");
        assert_eq!(clean_option("正确B6"), "6");
        assert_eq!(clean_option("80级B"), "80级");
        assert_eq!(clean_option("50级D"), "50级");
        assert_eq!(clean_option("黄金海滩B"), "黄金海滩");
        assert_eq!(best_choice("3种", &["5种".into(), "6种".into(), "3中".into(), "8种".into()]).as_deref(), Some("C"));
    }

    #[test]
    fn tank_answer_maps_to_roman_option() {
        let options = vec!["M1A1".into(), "T-72".into(), "豹I".into(), "豹II".into()];
        assert_eq!(best_choice("豹II", &options).as_deref(), Some("D"));
        assert_eq!(best_choice("豹I", &options).as_deref(), Some("C"));
        assert_eq!(best_choice("T-72", &options).as_deref(), Some("B"));
        let dates = vec!["1945年4月".into(), "1945年8月".into(), "1945年9月".into(), "1945年5月".into()];
        assert_eq!(best_choice("1945年5月", &dates).as_deref(), Some("D"));
        assert_eq!(best_choice("16558", &dates), None);
    }

    #[test]
    fn cache_follows_new_question() {
        let previous = QuizHit {
            id: 70,
            version: "all".into(),
            question: "第二次世界大战中，以下国家中被德国最先攻占的是：".into(),
            answer: "波兰".into(),
            score: 1.0,
            choice: Some("B".into()),
            options: vec!["法国".into(), "波兰".into(), "希腊".into(), "比利时".into()],
            ocr_question: "第二次世界大战中，以下国家中被德国最先攻占的是：".into(),
            revealed: true,
            clicks: Vec::new(),
        };
        let next = QuizHit {
            id: 0,
            version: String::new(),
            question: String::new(),
            answer: String::new(),
            score: 0.0,
            choice: None,
            options: vec!["30分钟".into(), "5分钟".into(), "10分钟".into(), "15分钟".into()],
            ocr_question: "联盟军演的一场战斗持续多长时间?".into(),
            revealed: false,
            clicks: Vec::new(),
        };
        assert!(keep_cache(Some(&previous), &next));
        assert!(!usable_answer("KC"));
        assert_eq!(reveal_hit(Some(&previous), "B").unwrap().answer, "波兰");
    }

    #[test]
    fn unmatched_question_saves_screenshot() {
        let frame = load_bgr(&crate::paths::sample_path(&project_root(), "quiz.png")).unwrap();
        let hit = recognize(&frame, &[]).unwrap();
        assert!(hit.answer.is_empty());
        assert!(!hit.ocr_question.is_empty());
        let dir = project_root().join("quiz_misses");
        let before: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        record_miss(&frame, &hit);
        let created: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| !before.contains(path))
            .collect();
        assert!(created.iter().any(|path| path.extension().and_then(|ext| ext.to_str()) == Some("png")));
        assert!(created.iter().any(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt")));
        for path in created {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn excel_serial_becomes_date_text() {
        assert_eq!(decode_bank_answer("16558".into()), "1945年5月");
        assert_eq!(decode_bank_answer("16565".into()), "1945年5月8日");
        assert_eq!(decode_bank_answer("145000".into()), "145000");
    }

    #[test]
    fn learned_answer_updates_similar_question() {
        let mut bank = sample_bank();
        let question = bank[0].question.clone();
        remember_answer(&mut bank, &question, "1938年", false);
        assert_eq!(bank[0].answer, "1938年");
        remember_answer(&mut bank, "这是一道题库里没有的新题目内容", "新答案", false);
        assert!(bank.iter().any(|item| item.answer == "新答案"));
    }

    #[test]
    fn learned_answer_does_not_overwrite_similar_other_question() {
        let mut bank = vec![
            QuizItem {
                id: 166,
                version: "all".into(),
                question: "自由重坦相较于其他阵营重坦的特点是：".into(),
                answer: "对建筑与工事造成的伤害更高".into(),
            },
            QuizItem {
                id: 171,
                version: "all".into(),
                question: "以下军官中，哪位军官的雕像可以通过完成主线任务获取？".into(),
                answer: "珀西".into(),
            },
            QuizItem {
                id: 238,
                version: "cn".into(),
                question: "赤熊中坦相较于其他阵营中坦的特点是：".into(),
                answer: "脱离战斗后自动恢复耐久".into(),
            },
        ];
        remember_answer(&mut bank, "赤熊中坦相较于其他阵营中坦的特点是：", "脱离战斗后自动恢复耐久", false);
        remember_answer(&mut bank, "以下军官中，哪位的雕像不能通过军官任务获得?", "提灯天使", false);
        assert_eq!(bank[0].answer, "对建筑与工事造成的伤害更高");
        assert_eq!(bank[1].answer, "珀西");
        assert_eq!(bank[2].answer, "脱离战斗后自动恢复耐久");
        assert!(bank.iter().any(|item| item.question.contains("不能通过军官任务") && item.answer == "提灯天使"));
    }

    #[test]
    fn learned_urls_prefer_relay() {
        assert_eq!(LEARNED_URLS[0], "https://relay.2000gallery.art/warpath/learned");
        assert_eq!(LEARNED_URLS[1], "https://warpath-quiz-bank.zhibei66.workers.dev/learned");
    }

    #[test]
    fn merge_learned_keeps_official_and_adds_new_question() {
        let mut bank = sample_bank();
        let official_question = bank[0].question.clone();
        let official = bank[0].answer.clone();
        let changed = merge_learned(
            &mut bank,
            &[
                QuizItem {
                    id: 1,
                    version: "learned".into(),
                    question: official_question,
                    answer: official.clone(),
                },
                QuizItem {
                    id: 2,
                    version: "learned".into(),
                    question: "联盟军演的一场战斗持续多长时间?".into(),
                    answer: "15分钟".into(),
                },
            ],
        );
        assert_eq!(changed, 1);
        assert_eq!(bank[0].answer, official);
        assert!(bank.iter().any(|item| item.question.contains("联盟军演的一场战斗") && item.answer == "15分钟"));
    }

    #[test]
    fn merge_learned_restores_answer_after_official_refresh() {
        let mut bank = vec![QuizItem {
            id: 194,
            version: "cn".into(),
            question: "蓝鹰阵营榴弹炮对工事伤害倍率是多少？".into(),
            answer: "3".into(),
        }];
        let changed = merge_learned(
            &mut bank,
            &[QuizItem {
                id: 1,
                version: "learned".into(),
                question: "蓝鹰阵营榴弹炮对工事伤害倍率是多少？".into(),
                answer: "300%".into(),
            }],
        );
        assert_eq!(changed, 1);
        assert_eq!(bank[0].answer, "300%");
        assert_eq!(bank[0].version, "learned");
    }

    #[test]
    fn reveal_ocr_junk_is_rejected_or_cleaned() {
        assert_eq!(clean_answer("大幅降低受到伤害  诊"), "大幅降低受到伤害");
        assert_eq!(clean_answer("冬猎R"), "冬猎");
        assert_eq!(clean_answer("Me262TTR"), "Me262");
        assert_eq!(clean_answer("弹药可以用于陆军TR"), "弹药可以用于陆军");
        assert_eq!(clean_answer("豹II"), "豹II");
        assert!(!usable_answer("X"));
        assert!(!usable_answer("i"));
        assert!(usable_answer("20"));
        assert!(usable_answer("9"));
        assert!(usable_answer("Me262"));
        assert!(usable_answer("M1A1"));
        assert!(!usable_answer("MAS4"));
        assert!(!question_formed("止收建工亩比共但的性效田右."));
        assert!(!question_formed("为了身体健康，应该好好休息了"));
        assert!(!question_formed("当前报名人数：1"));
        assert!(question_formed("步兵修建工事后能获得的特殊效果有："));
        let mut bank = vec![QuizItem {
            id: 26,
            version: "all".into(),
            question: "世界上第一款喷气式战斗机是：".into(),
            answer: "Me262".into(),
        }];
        remember_answer(&mut bank, "世界上第一款喷气式战斗机是：", "Me262TTR", false);
        remember_answer(&mut bank, "当总指挥部达到多少级时，空投间隔时间变为240秒？", "X", false);
        remember_answer(&mut bank, "当前报名人数：1", "i", false);
        assert_eq!(bank.len(), 1);
        assert_eq!(bank[0].answer, "Me262");
        let mut ammo = vec![QuizItem {
            id: 189,
            version: "all".into(),
            question: "关于弹药，以下描述不准确的是？".into(),
            answer: "弹药可以用于陆军兵卡的改造".into(),
        }];
        remember_answer(&mut ammo, "关于弹药，以下描述不准确的是？", "弹药可以用于陆军TR", false);
        assert_eq!(ammo[0].answer, "弹药可以用于陆军兵卡的改造");
        let mut ratio = vec![QuizItem {
            id: 194,
            version: "cn".into(),
            question: "蓝鹰阵营榴弹炮对工事伤害倍率是多少？".into(),
            answer: "3".into(),
        }];
        remember_answer(&mut ratio, "蓝鹰阵营榴弹炮对工事伤害倍率是多少?", "300%", false);
        assert_eq!(ratio[0].answer, "300%");
    }

    #[test]
    fn cache_keeps_prereveal_options() {
        let previous = QuizHit {
            id: 164,
            version: "all".into(),
            question: "步兵修建工事后能获得的特殊效果有：".into(),
            answer: "大幅降低受到伤害".into(),
            score: 1.0,
            choice: Some("D".into()),
            options: vec![
                "大幅提升造成伤害".into(),
                "大幅提高射击精度".into(),
                "增加射程".into(),
                "大幅降低受到伤害".into(),
            ],
            ocr_question: "步兵修建工事后能获得的特殊效果有：".into(),
            revealed: false,
            clicks: Vec::new(),
        };
        let revealed = QuizHit {
            revealed: true,
            options: vec![
                "大幅提升造成伤害".into(),
                "大幅提高射击精度".into(),
                "增加射程".into(),
                "大幅降低受到伤害  诊".into(),
            ],
            ..previous.clone()
        };
        assert!(!keep_cache(Some(&previous), &revealed));
        assert_eq!(reveal_hit(Some(&previous), "D").unwrap().answer, "大幅降低受到伤害");
    }

    #[test]
    fn live_lobby_and_rest_screens_are_ignored() {
        let rest = project_root().join("dist/warpath_helper/quiz_misses/miss_20261226_001501_445.png");
        let signup = project_root().join("dist/warpath_helper/quiz_misses/learned_20261226_002409_598.png");
        if rest.exists() {
            let frame = load_bgr(&rest).unwrap();
            assert!(recognize(&frame, &[]).is_err());
        }
        if signup.exists() {
            let frame = load_bgr(&signup).unwrap();
            assert!(recognize(&frame, &[]).is_err());
        }
    }
}
