use super::*;

pub(super) fn remember_answer(bank: &mut Vec<QuizItem>, question: &str, answer: &str, upload_async: bool) {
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
            bank[index].version = "local-reveal".into();
            write_bank(bank);
            upload_learned(question, &answer, upload_async);
            crate::logln!("已用揭晓答案更新题库");
            return;
        }
    }
    let id = bank.iter().map(|item| item.id).max().unwrap_or(0) + 1;
    bank.push(QuizItem {
        id,
        version: "local-reveal".into(),
        question: question.to_string(),
        answer: answer.clone(),
    });
    write_bank(bank);
    upload_learned(question, &answer, upload_async);
    crate::logln!("已把揭晓答案写入题库");
}

// Shared answers have no revision timestamps. A locally observed correction
// wins until the game reveals a new answer for that same question.
pub(super) fn restore_reveals(bank: &mut Vec<QuizItem>, local: &[QuizItem]) {
    for row in local.iter().filter(|r| r.version == "local-reveal" && usable_answer(&r.answer)) {
        let key = normalize(&row.question);
        if let Some(entry) = bank.iter_mut().find(|r| normalize(&r.question) == key) {
            entry.answer.clone_from(&row.answer);
            entry.version.clone_from(&row.version);
        } else {
            let mut copy = row.clone();
            copy.id = bank.iter().map(|r| r.id).max().unwrap_or(0) + 1;
            bank.push(copy);
        }
    }
}

pub(super) fn merge_learned(bank: &mut Vec<QuizItem>, incoming: &[QuizItem]) -> usize {
    let mut changed = 0;
    for item in incoming {
        let question = item.question.trim();
        let answer = clean_answer(&item.answer);
        if !question_formed(question) || !usable_answer(&answer) {
            continue;
        }
        if let Some((index, score)) = best_bank_match(bank, question) {
            if score >= 0.82 {
                if bank[index].version != "local-reveal" && should_replace_answer(&bank[index].answer, &answer) {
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
        if update { restore_reveals(&mut bank, local_items); }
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

pub(super) fn maybe_gunzip(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut decoder = flate2::read::GzDecoder::new(bytes);
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut decoder, &mut out).context("题库 gzip 解压失败")?;
        return Ok(out);
    }
    Ok(bytes.to_vec())
}

pub(super) fn decode_bank_answer(answer: String) -> String {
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

pub(super) fn parse_bank(bytes: &[u8]) -> Result<Vec<QuizItem>> {
    parse_bank_items(bytes, false)
}

pub(super) fn parse_bank_items(bytes: &[u8], allow_empty: bool) -> Result<Vec<QuizItem>> {
    let value: Value = serde_json::from_slice(bytes)?;
    let rows = value.as_array().context("题库顶层不是数组")?;
    let repairs: Vec<Value> = serde_json::from_str(include_str!("../../server/learned-repairs.json"))?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(question) = row.get("question").and_then(Value::as_str) else {
            continue;
        };
        if question.is_empty() || question.contains("测试标记") || question.contains("并非游戏题目") {
            continue;
        }
        let mut answer = match row.get("answer") {
            Some(Value::String(text)) => decode_bank_answer(text.clone()),
            Some(other) => decode_bank_answer(other.to_string().trim_matches('"').to_string()),
            None => String::new(),
        };
        // Repair before merging: old values can otherwise win the shorter-answer guard.
        if let Some(fix) = repairs.iter().find(|r| {
            r["bad"].as_str() == Some(answer.as_str())
                && normalize(question) == normalize(r["question"].as_str().unwrap_or_default())
        }) {
            answer = fix["answer"].as_str().context("invalid learned repair")?.to_owned();
        }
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
