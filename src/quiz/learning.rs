use super::*;

pub(super) fn record_miss(frame: &Bgr, hit: &QuizHit) {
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

pub(super) fn reveal_hit(cache: Option<&QuizHit>, choice: &str) -> Option<QuizHit> {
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

pub(super) fn reveal_answer_for(cache: Option<&QuizHit>, hit: &QuizHit, choice: Option<&str>) -> String {
    if let Some(choice) = choice {
        if let Some(revealed) = reveal_hit(cache, choice) {
            return revealed.answer;
        }
        if let Some(revealed) = reveal_hit(Some(hit), choice) {
            return revealed.answer;
        }
    }
    let cleaned = clean_answer(&hit.answer);
    if usable_answer(&cleaned) {
        cleaned
    } else {
        String::new()
    }
}

pub(super) fn finish_miss(frame: &Bgr, hit: &QuizHit) {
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
