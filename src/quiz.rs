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

mod click;
use click::*;
mod bank;
use bank::*;
mod sync;
use sync::*;
mod recognition;
use recognition::*;
mod learning;
use learning::*;
pub use bank::{load_bank, search};
pub use click::option_selected;
pub use recognition::{normalize, similarity, recognize, scan_reveal_choice};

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
        if hit.revealed {
            let answer = reveal_answer_for(None, &hit, scan_reveal_choice(&frame).as_deref().or(hit.choice.as_deref()));
            if usable_answer(&answer) {
                remember_answer(&mut bank, &hit.ocr_question, &answer, false);
                let mut learned_hit = hit.clone();
                learned_hit.answer = answer;
                finish_miss(&frame, &learned_hit);
            }
        }
        report(&hit);
        return Ok(());
    }
    host::init_dpi();
    crate::ocr::warmup()?;
    let connect = || -> Result<Host> {
        let hwnd = crate::background::locate_game()?;
        if args.click {
            host::ensure_click_access(hwnd)?;
        }
        let mut host = Host::new(hwnd)?;
        host.background = Some(crate::background::BackgroundWindow::new(hwnd)?);
        Ok(host)
    };
    let mut capture_retry = crate::recovery::Recovery::default();
    let mut ocr_retry = crate::recovery::Recovery::default();
    let mut host = loop {
        match connect() {
            Ok(host) => break host,
            Err(err) if args.watch => capture_retry.pause("连接竞答窗口", err, f10_held)?,
            Err(err) => return Err(err),
        }
    };
    if args.click {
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
    let mut round_start = Instant::now();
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
                capture_retry.reset();
                let captured = started.elapsed();
                let needs_reveal = cache.as_ref().is_some_and(|hit| !hit.ocr_question.is_empty() && hit.ocr_question != learned);
                if needs_reveal && quiz_frame_ready(&frame) {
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
                        let recognition = last_attempt.elapsed();
                        ocr_retry.reset();
                        if stable_count == 0 {
                            round_start = started;
                        }
                        if question_formed(&hit.ocr_question) {
                            if similarity(&stable_text, &hit.ocr_question) >= 0.78 {
                                stable_count = stable_count.saturating_add(1);
                            } else {
                                round_start = started;
                                stable_text = hit.ocr_question.clone();
                                stable_count = 1;
                            }
                        } else {
                            stable_count = 0;
                        }
                        let fast = args.watch && args.click && stable_count == 1 && exact_choice(&hit);
                        let ready = !args.watch || stable_count >= 2 || fast;
                        let key = format!("{}|{}", hit.ocr_question, hit.choice.as_deref().unwrap_or(""));

                        if ready && args.click && !hit.revealed && key != clicked && !hit.ocr_question.is_empty() {
                            let click_start = Instant::now();
                            match click_hit(&host, &frame, &hit, round_start) {
                                Ok(true) => {
                                    clicked = key.clone();
                                    crate::logln!(
                                        "本轮用时 {} ms（首帧至选中，{}；末帧截图 {} ms，识别匹配 {} ms，点击确认 {} ms）",
                                        round_start.elapsed().as_millis(), if fast { "单帧精确" } else { "稳定确认" }, captured.as_millis(),
                                        recognition.as_millis(), click_start.elapsed().as_millis()
                                    );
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
                        if ready && hit.revealed && hit.ocr_question != learned {
                            let answer = reveal_answer_for(
                                cache.as_ref(),
                                &hit,
                                scan_reveal_choice(&frame).as_deref().or(hit.choice.as_deref()),
                            );
                            if usable_answer(&answer) {
                                learned = hit.ocr_question.clone();
                                remember_answer(&mut bank, &hit.ocr_question, &answer, true);
                                let mut learned_hit = hit.clone();
                                learned_hit.answer = answer;
                                if learned_hit.choice.is_none() {
                                    learned_hit.choice = scan_reveal_choice(&frame);
                                }
                                finish_miss(&frame, &learned_hit);
                            }
                        }
                        if ready && key != previous && question_formed(&hit.ocr_question) {
                            previous = key;
                            if hit.answer.is_empty() {
                                record_miss(&frame, &hit);
                            }
                            report(&hit);
                        } else if !args.watch && hit.ocr_question.is_empty() {
                            crate::logln!("画面上没有读到题目");
                        }
                    }
                    Err(err) => {
                        last_ok = false;
                        if !args.watch {
                            return Err(err);
                        }
                        stable_count = 0;
                        if err.is::<NoQuestion>() {
                            ocr_retry.reset();
                            note(&mut last_note, &err.to_string());
                        } else {
                            ocr_retry.pause("竞答识别", err, f10_held)?;
                        }
                    }
                }
            }
            Err(err) => {
                last_ok = false;
                if !args.watch {
                    return Err(err);
                }
                cache = None;
                stable_count = 0;
                stable_text.clear();
                capture_retry.pause("竞答截图", err, f10_held)?;
                host = loop {
                    match connect() {
                        Ok(new_host) => break new_host,
                        Err(err) => capture_retry.pause("重连竞答窗口", err, f10_held)?,
                    }
                };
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

fn f10_held() -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(121) as u16 & 0x8000 != 0 }
}

#[cfg(test)]
mod tests;
