use super::*;

const BANK_URL: &str = "https://i.dmzgame.com/warpath/wiki/json/db-dati.json";
pub(super) const LEARNED_URLS: &[&str] = &[
    "https://relay.2000gallery.art/warpath/learned",
    "https://warpath-quiz-bank.zhibei66.workers.dev/learned",
];
const LEARNED_TOKEN: &str = "a5cc88b80592ec1739dc074a956288f20734160c94a666f8f772094d5ea52edb";

pub(super) fn download_bank() -> Result<Vec<QuizItem>> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime.block_on(async {
        let client = http_client(30)?;
        let bytes = client.get(BANK_URL).send().await?.error_for_status()?.bytes().await?;
        parse_bank(&maybe_gunzip(&bytes)?).context("题库不是有效 JSON")
    })
}

pub(super) fn fetch_learned() -> Result<Vec<QuizItem>> {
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

pub(super) fn upload_learned(question: &str, answer: &str, upload_async: bool) {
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
