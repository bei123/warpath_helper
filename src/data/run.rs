use anyhow::{Result, bail};
use chrono::Local;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::analyze::analyze_pid_map_with_stats;
use super::api::{ApiClient, field_i64, field_str};
use super::excel::{export_all_guilds, export_guild_report};
use super::kvk::{
    export_all_servers, export_battlefield, extract_pids, fetch_pid_details, list_seasons, list_servers,
};
use crate::control::stop_requested;
use crate::paths::project_root;

#[derive(Clone, Debug)]
pub struct DataArgs {
    pub mode: String,
    pub gid: Option<i64>,
    pub gids: Option<String>,
    pub current_date: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub output_dir: Option<PathBuf>,
    pub wid: i64,
    pub end_day: Option<i64>,
    pub server: Option<String>,
    pub all_servers: bool,
    pub member_avg: bool,
    pub max_concurrent: usize,
    pub max_retries: u32,
    pub retry_delay: u64,
}

fn default_day() -> String {
    (Local::now().date_naive() - chrono::Duration::days(1))
        .format("%Y%m%d")
        .to_string()
}

fn parse_day(text: &str) -> Result<i64> {
    let day: i64 = text.parse()?;
    let raw = format!("{day:08}");
    chrono::NaiveDate::parse_from_str(&raw, "%Y%m%d")?;
    Ok(day)
}

fn output_root(args: &DataArgs) -> PathBuf {
    args.output_dir
        .clone()
        .unwrap_or_else(|| project_root().join("warpath_reports"))
}

fn ensure_dirs(root: &Path) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let guild = root.join("guild_data");
    let pid = root.join("pid_data");
    let reports = root.join("reports");
    for dir in [root, &guild, &pid, &reports] {
        fs::create_dir_all(dir)?;
    }
    Ok((guild, pid, reports))
}

fn save_json(path: &Path, value: &Value) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

async fn fetch_guild(api: &ApiClient, gid: i64, day: &str) -> Result<Value> {
    let body = api
        .get_json("guild_member", &[("gid", gid.to_string()), ("day", day.to_string())])
        .await?;
    if body.get("Code").and_then(Value::as_i64) != Some(0) {
        bail!(
            "获取公会 {gid} 失败: {}",
            body.get("Message").and_then(Value::as_str).unwrap_or("未知错误")
        );
    }
    Ok(body)
}

async fn run_guilds(api: &ApiClient, args: &DataArgs, gids: &[i64]) -> Result<()> {
    let current = args.current_date.clone().unwrap_or_else(default_day);
    let start = parse_day(args.start_date.as_deref().unwrap_or(&current))?;
    let end = parse_day(args.end_date.as_deref().unwrap_or(&current))?;
    if start > end {
        bail!("开始日期不能晚于结束日期");
    }
    let root = output_root(args);
    let (guild_dir, pid_dir, report_dir) = ensure_dirs(&root)?;
    for gid in gids {
        if stop_requested() {
            bail!("已停止");
        }
        crate::logln!("开始收集公会 {gid} 在 {current} 的数据");
        let current_day = parse_day(&current)?;
        if current_day < start || current_day > end {
            crate::logln!("成员名单日期 {current} 不在统计区间 {start}-{end} 内，将按该日名单统计这段时间的战绩");
        }
        let body = fetch_guild(api, *gid, &current).await?;
        let pids = extract_pids(&body);
        if pids.is_empty() {
            bail!("公会 {gid} 在 {current} 未找到有效成员，当天数据可能尚未更新，可改用前一天");
        }
        let gnick = body
            .get("Data")
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .map(|row| field_str(row, "gnick"))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown".into());
        let guild_file = guild_dir.join(format!("guild_data_{gid}_{current}.json"));
        save_json(&guild_file, &body)?;
        crate::logln!("成功获取数据，找到 {} 个PID", pids.len());
        let pid_map = fetch_pid_details(api, &pids, Some(start)).await?;
        let pid_file = pid_dir.join(format!("{gnick}_{gid}_pids_data.json"));
        save_json(&pid_file, &pid_map)?;
        crate::logln!("PID数据已保存到: {}", pid_file.display());
        let (users, stats) = analyze_pid_map_with_stats(&pid_map, start, end);
        if stats.failed > 0 || stats.partial > 0 || stats.empty > 0 {
            crate::logln!(
                "公会 {gid} 有 {} 名成员获取失败，{} 名战绩不完整，{} 名在统计区间内没有战绩",
                stats.failed,
                stats.partial,
                stats.empty
            );
        }
        let report = report_dir.join(format!("final_report_{gnick}_{gid}_{current}.xlsx"));
        export_guild_report(&report, &users)?;
        crate::logln!("公会 {gnick}({gid}) 的报告已生成: {}", report.display());
    }
    Ok(())
}

async fn run_all_guilds(api: &ApiClient, args: &DataArgs) -> Result<()> {
    let day = args.current_date.clone().unwrap_or_else(default_day);
    let root = output_root(args);
    let (guild_dir, _, report_dir) = ensure_dirs(&root)?;
    crate::logln!("开始收集全服联盟数据，日期: {day}");
    let mut page = 1;
    let mut rows = Vec::new();
    loop {
        if stop_requested() {
            bail!("已停止");
        }
        let data = api
            .data_field(
                "rank_guild",
                &[
                    ("day", day.clone()),
                    ("wid", args.wid.to_string()),
                    ("ccid", "0".into()),
                    ("rank", "power".into()),
                    ("is_benfu", "1".into()),
                    ("is_quanfu", "1".into()),
                    ("page", page.to_string()),
                    ("perPage", "500".into()),
                ],
            )
            .await?;
        let chunk = data.as_array().cloned().unwrap_or_default();
        let n = chunk.len();
        rows.extend(chunk);
        if n < 500 {
            break;
        }
        page += 1;
        if page > 100 {
            crate::logln!("联盟排行超过 {} 条，后续页未继续拉取", rows.len());
            break;
        }
    }
    if rows.is_empty() {
        bail!("日期 {day} 没有联盟排行数据，当天数据可能尚未更新，可改用前一天");
    }
    let raw = json!({"Code": 0, "Message": "ok", "Data": rows});
    let json_path = guild_dir.join(format!("all_guilds_{day}.json"));
    save_json(&json_path, &raw)?;
    let excel_path = guild_dir.join(format!("all_guilds_{day}.xlsx"));
    export_all_guilds(&excel_path, raw.get("Data").and_then(Value::as_array).unwrap())?;
    let total_power: i64 = raw["Data"].as_array().unwrap().iter().map(|r| field_i64(r, "power")).sum();
    let total_kills: i64 = raw["Data"].as_array().unwrap().iter().map(|r| field_i64(r, "kil")).sum();
    let stats = json!({
        "date": day,
        "wid": args.wid,
        "is_quanfu": true,
        "statistics": {
            "total_guilds": raw["Data"].as_array().unwrap().len(),
            "total_power": total_power,
            "total_kills": total_kills
        },
        "raw_data_file": json_path,
        "excel_path": excel_path
    });
    let stats_path = report_dir.join(format!("all_guilds_stats_{day}.json"));
    save_json(&stats_path, &stats)?;
    crate::logln!("全服联盟数据统计:");
    crate::logln!("- 总公会数: {}", raw["Data"].as_array().unwrap().len());
    crate::logln!("- 总战力: {total_power}");
    crate::logln!("- 总击杀数: {total_kills}");
    crate::logln!("原始数据已保存到: {}", json_path.display());
    crate::logln!("Excel 已保存到: {}", excel_path.display());
    Ok(())
}

pub fn run_data(args: DataArgs) -> Result<()> {
    crate::control::watch_ui_stdin();
    crate::control::claim_data_instance()?;
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async move {
        let api = ApiClient::new(args.max_concurrent, args.max_retries, args.retry_delay)?;
        match args.mode.as_str() {
            "single" => {
                let gid = args.gid.ok_or_else(|| anyhow::anyhow!("请输入公会ID"))?;
                run_guilds(&api, &args, &[gid]).await
            }
            "multi" => {
                let text = args.gids.clone().unwrap_or_default();
                let gids = text
                    .split(',')
                    .map(|s| s.trim().parse::<i64>())
                    .collect::<Result<Vec<_>, _>>()?;
                if gids.len() < 2 {
                    bail!("多公会分析需要至少两个公会ID");
                }
                run_guilds(&api, &args, &gids).await
            }
            "all" => run_all_guilds(&api, &args).await,
            "seasons" => {
                let seasons = list_seasons(&api).await?;
                let _ = writeln!(std::io::stdout(), "{}", serde_json::to_string(&json!({ "seasons": seasons }))?);
                crate::control::flush_stdio();
                Ok(())
            }
            "servers" => {
                let end_day = args.end_day.ok_or_else(|| anyhow::anyhow!("查看场次列表需要结束日"))?;
                let servers = list_servers(&api, end_day).await?;
                let _ = writeln!(std::io::stdout(), "{}", serde_json::to_string(&json!({ "servers": servers }))?);
                crate::control::flush_stdio();
                Ok(())
            }
            "kvk" => {
                let end_day = args.end_day.ok_or_else(|| anyhow::anyhow!("赛季战场分析需要结束日"))?;
                let root = output_root(&args);
                fs::create_dir_all(&root)?;
                if args.all_servers {
                    let output = root.join(format!("kvk_all_{end_day}.xlsx"));
                    export_all_servers(&api, end_day, &output).await
                } else {
                    let server = args.server.clone().filter(|s| !s.trim().is_empty()).ok_or_else(|| {
                        anyhow::anyhow!("请选择场次，或勾选导出全部场次")
                    })?;
                    let safe: String = server.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
                    let output = root.join(format!("kvk_{end_day}_{safe}.xlsx"));
                    export_battlefield(&api, end_day, &server, &output, args.member_avg).await
                }
            }
            other => bail!("未知数据分析模式 {other}"),
        }
    })
}
