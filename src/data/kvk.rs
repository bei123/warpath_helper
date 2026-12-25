use anyhow::{Result, bail};
use chrono::{Duration, Local, NaiveDate};
use rust_xlsxwriter::Workbook;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

use super::analyze::{analyze_pid_map_with_stats, trimmed_mean};
use super::api::{ApiClient, field_i64, field_str};
use super::excel::{TableCell, write_table, write_typed_table, write_typed_table_freeze};
use crate::control::stop_requested;

pub async fn list_seasons(api: &ApiClient) -> Result<Vec<Value>> {
    let data = api.data_field("KvkList", &[]).await?;
    let mut rows = data.as_array().cloned().unwrap_or_default();
    rows.retain(|r| r.get("end_day").is_some());
    rows.sort_by_key(|r| std::cmp::Reverse(field_i64(r, "end_day")));
    Ok(rows)
}

pub async fn list_servers(api: &ApiClient, end_day: i64) -> Result<BTreeMap<String, Vec<String>>> {
    let data = api
        .data_field("ServerList", &[("end_day", end_day.to_string())])
        .await?;
    let mut out = BTreeMap::new();
    if let Some(map) = data.as_object() {
        for (kind, list) in map {
            let servers = list
                .as_array()
                .map(|rows| rows.iter().map(super::api::json_str).collect())
                .unwrap_or_default();
            out.insert(kind.clone(), servers);
        }
    }
    Ok(out)
}

pub async fn server_detail(api: &ApiClient, end_day: i64, server: &str) -> Result<Vec<Value>> {
    let data = api
        .data_field(
            "ServerDetail",
            &[("end_day", end_day.to_string()), ("server", server.to_string())],
        )
        .await?;
    Ok(data.as_array().cloned().unwrap_or_default())
}

fn kind_cn(kind: &str) -> String {
    let low = kind.to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix("legend") {
        format!("传奇{rest}")
    } else if let Some(rest) = low.strip_prefix("gold") {
        format!("黄金{rest}")
    } else {
        kind.to_string()
    }
}

fn alliance_label(row: &Value, idx: usize) -> String {
    let base = {
        let s = field_str(row, "sname");
        if s.is_empty() { field_str(row, "fname") } else { s }
    };
    let base = if base.trim().is_empty() {
        format!("联盟{}", idx + 1)
    } else {
        base
    };
    base.chars().take(31).collect()
}

fn kill_death_ratio(row: &Value) -> TableCell {
    let di = field_i64(row, "di");
    let kil = field_i64(row, "kil");
    if di <= 0 {
        TableCell::Text(String::new())
    } else {
        TableCell::Float(((kil as f64 / di as f64) * 10000.0).round() / 10000.0)
    }
}

pub fn horizontal_table(detail: &[Value], max_alliances: usize) -> (Vec<String>, Vec<Vec<TableCell>>) {
    let mut rows = detail.to_vec();
    rows.sort_by_key(|r| std::cmp::Reverse(field_i64(r, "power")));
    rows.truncate(max_alliances);
    let mut header = vec!["指标".to_string()];
    header.extend(dedupe_labels(
        rows.iter()
            .enumerate()
            .map(|(i, r)| alliance_label(r, i))
            .collect(),
    ));
    let metrics: Vec<(&str, Box<dyn Fn(&Value) -> TableCell>)> = vec![
        ("全名", Box::new(|r| TableCell::Text(field_str(r, "fname")))),
        ("简称", Box::new(|r| TableCell::Text(field_str(r, "sname")))),
        ("盟主", Box::new(|r| TableCell::Text(field_str(r, "owner")))),
        ("当前战力", Box::new(|r| TableCell::Int(field_i64(r, "power")))),
        ("赛季击杀", Box::new(|r| TableCell::Int(field_i64(r, "kil")))),
        ("赛季死亡(DI)", Box::new(|r| TableCell::Int(field_i64(r, "di")))),
        ("初始战力", Box::new(|r| TableCell::Int(field_i64(r, "start_power")))),
        ("初始击杀", Box::new(|r| TableCell::Int(field_i64(r, "start_kil")))),
        ("战力变化", Box::new(|r| TableCell::Int(field_i64(r, "c_power")))),
        ("击杀变化", Box::new(|r| TableCell::Int(field_i64(r, "c_kil")))),
        ("击杀/死亡比", Box::new(kill_death_ratio)),
        ("档位", Box::new(|r| TableCell::Text(field_str(r, "grade")))),
        ("场次类型", Box::new(|r| TableCell::Text(field_str(r, "kind")))),
        ("服务器", Box::new(|r| TableCell::Text(field_str(r, "server")))),
        ("GID", Box::new(|r| TableCell::Int(field_i64(r, "gid")))),
    ];
    let body = metrics
        .into_iter()
        .map(|(name, getter)| {
            let mut row = vec![TableCell::Text(name.to_string())];
            row.extend(rows.iter().map(|r| getter(r)));
            row
        })
        .collect();
    (header, body)
}

fn dedupe_labels(labels: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    let mut out = Vec::new();
    for label in labels {
        let n = seen.entry(label.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            out.push(label);
        } else {
            let suffix = format!("_{n}");
            let keep = 31usize.saturating_sub(suffix.chars().count());
            let base: String = label.chars().take(keep).collect();
            out.push(format!("{base}{suffix}").chars().take(31).collect());
        }
    }
    out
}

fn roster_days(start_ymd: i64, end_ymd: i64) -> Vec<String> {
    let parse = |v: i64| NaiveDate::parse_from_str(&format!("{v:08}"), "%Y%m%d").ok();
    let (Some(start), Some(end)) = (parse(start_ymd), parse(end_ymd)) else {
        return vec![format!("{end_ymd:08}")];
    };
    if end < start {
        return vec![format!("{end_ymd:08}")];
    }
    let today = Local::now().date_naive();
    let mut first = if today <= end { today } else { end };
    if first < start {
        first = end;
    }
    let mut out = Vec::new();
    let mut day = first;
    while day >= start {
        out.push(day.format("%Y%m%d").to_string());
        day -= Duration::days(1);
    }
    out
}

async fn fetch_guild_members(api: &ApiClient, gid: i64, days: &[String]) -> Result<(Value, String)> {
    let mut last = Value::Null;
    for day in days {
        if stop_requested() {
            bail!("已停止");
        }
        let body = api
            .get_json("guild_member", &[("gid", gid.to_string()), ("day", day.clone())])
            .await?;
        last = body.clone();
        if body.get("Code").and_then(Value::as_i64) != Some(0) {
            continue;
        }
        let pids = extract_pids(&body);
        if !pids.is_empty() {
            crate::logln!("guild_member 成功 gid={gid} 使用日期={day} 成员数={}", pids.len());
            return Ok((body, day.clone()));
        }
    }
    Ok((last, String::new()))
}

pub fn extract_pids(body: &Value) -> Vec<i64> {
    body.get("Data")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let pid = field_i64(row, "pid");
                    if pid > 0 { Some(pid) } else { None }
                })
                .collect()
        })
        .unwrap_or_default()
}

const PID_PAGE_SIZE: usize = 200;
const PID_PAGE_LIMIT: i32 = 40;

async fn fetch_one_pid(api: &ApiClient, pid: i64, start_day: Option<i64>) -> Result<Value> {
    let mut page = 1;
    let mut merged: Option<Value> = None;
    let mut all_rows = Vec::new();
    loop {
        if stop_requested() {
            bail!("已停止");
        }
        let value = match api
            .get_json(
                "pid_detail",
                &[
                    ("pid", pid.to_string()),
                    ("page", page.to_string()),
                    ("perPage", PID_PAGE_SIZE.to_string()),
                ],
            )
            .await
        {
            Ok(value) => value,
            Err(err) if !all_rows.is_empty() => {
                crate::logln!("PID {pid} 第 {page} 页获取失败，已保留前 {} 天: {err}", all_rows.len());
                let mut body = merged.unwrap_or_else(|| json!({"Code": 0, "Message": "ok", "Data": []}));
                body["Data"] = Value::Array(all_rows);
                body["partial"] = json!(true);
                return Ok(body);
            }
            Err(err) => return Err(err),
        };
        if value.get("Code").and_then(Value::as_i64) != Some(0) {
            if all_rows.is_empty() {
                return Ok(value);
            }
            crate::logln!(
                "PID {pid} 第 {page} 页返回错误，已保留前 {} 天",
                all_rows.len()
            );
            let mut body = merged.unwrap_or_else(|| json!({"Code": 0, "Message": "ok", "Data": []}));
            body["Data"] = Value::Array(all_rows);
            body["partial"] = json!(true);
            return Ok(body);
        }
        let rows = value
            .get("Data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let n = rows.len();
        let oldest = rows.iter().map(|row| field_i64(row, "day")).filter(|day| *day > 0).min();
        all_rows.extend(rows);
        merged = Some(value);
        if n < PID_PAGE_SIZE {
            break;
        }
        if let (Some(start), Some(old)) = (start_day, oldest) {
            if old < start {
                break;
            }
        }
        page += 1;
        if page > PID_PAGE_LIMIT {
            crate::logln!("PID {pid} 战绩超过 {} 天，后续历史未继续拉取", PID_PAGE_SIZE * PID_PAGE_LIMIT as usize);
            let mut body = merged.unwrap_or_else(|| json!({"Code": 0, "Message": "ok", "Data": []}));
            body["Data"] = Value::Array(all_rows);
            body["partial"] = json!(true);
            return Ok(body);
        }
    }
    let mut body = merged.unwrap_or_else(|| json!({"Code": 0, "Message": "ok", "Data": []}));
    if page > 1 {
        crate::logln!("PID {pid} 已拉取 {} 天战绩", all_rows.len());
    }
    body["Data"] = Value::Array(all_rows);
    Ok(body)
}

pub async fn fetch_pid_details(api: &ApiClient, pids: &[i64], start_day: Option<i64>) -> Result<Value> {
    let mut map = serde_json::Map::new();
    let mut tasks = Vec::new();
    for pid in pids {
        let api = api.clone();
        let pid = *pid;
        tasks.push(tokio::spawn(async move {
            let data = fetch_one_pid(&api, pid, start_day).await;
            (pid, data)
        }));
    }
    for task in tasks {
        if stop_requested() {
            bail!("已停止");
        }
        let (pid, data) = task.await?;
        match data {
            Ok(value) => {
                map.insert(pid.to_string(), value);
            }
            Err(err) => {
                crate::logln!("PID {pid} 获取失败: {err}");
                map.insert(pid.to_string(), json!({"error": "获取数据失败"}));
            }
        }
    }
    Ok(Value::Object(map))
}

async fn member_average_row(api: &ApiClient, row: &Value, start_day: i64, end_day: i64) -> Vec<String> {
    let gid = field_i64(row, "gid");
    let mut out = vec![
        field_str(row, "sname"),
        field_str(row, "fname"),
        gid.to_string(),
    ];
    if gid <= 0 {
        out.extend(std::iter::repeat(String::new()).take(8));
        out.push("无 GID".into());
        return out;
    }
    let days = roster_days(start_day, end_day);
    match fetch_guild_members(api, gid, &days).await {
        Ok((body, day)) if !day.is_empty() => {
            let pids = extract_pids(&body);
            match fetch_pid_details(api, &pids, Some(start_day)).await {
                Ok(pid_map) => {
                    let (users, stats) = analyze_pid_map_with_stats(&pid_map, start_day, end_day);
                    if stats.failed > 0 || stats.partial > 0 {
                        crate::logln!(
                            "赛季公会成员获取失败 {}，战绩不完整 {}",
                            stats.failed,
                            stats.partial
                        );
                    }
                    let kills: Vec<f64> = users.iter().map(|u| u.total_kills).collect();
                    let deaths: Vec<f64> = users.iter().map(|u| u.total_deaths).collect();
                    let ratios: Vec<f64> = users.iter().filter_map(|u| u.kill_ratio).collect();
                    let active: Vec<f64> = users.iter().map(|u| u.active_days as f64).collect();
                    let tech: Vec<f64> = users.iter().map(|u| u.tech_power).collect();
                    let fmt = |v: Option<f64>| v.map(|n| format!("{n:.2}")).unwrap_or_default();
                    out.push(users.len().to_string());
                    out.push(format!("{:.0}", kills.iter().sum::<f64>()));
                    out.push(format!("{:.0}", deaths.iter().sum::<f64>()));
                    out.push(fmt(trimmed_mean(&kills)));
                    out.push(fmt(trimmed_mean(&deaths)));
                    out.push(fmt(trimmed_mean(&ratios)));
                    out.push(fmt(trimmed_mean(&active)));
                    out.push(fmt(trimmed_mean(&tech)));
                    out.push(String::new());
                }
                Err(_) => {
                    out.extend(std::iter::repeat(String::new()).take(8));
                    out.push("成员数据拉取或计算失败".into());
                }
            }
        }
        _ => {
            out.extend(std::iter::repeat(String::new()).take(8));
            out.push("成员数据拉取或计算失败".into());
        }
    }
    out
}

pub async fn export_battlefield(
    api: &ApiClient,
    end_day: i64,
    server: &str,
    output: &Path,
    member_avg: bool,
) -> Result<()> {
    let detail = server_detail(api, end_day, server).await?;
    if detail.is_empty() {
        crate::logln!("ServerDetail 无数据，仍将生成带说明的 Excel");
    }
    let (header, metric_rows) = horizontal_table(&detail, 8);
    let mut workbook = Workbook::new();
    let meta_headers = vec![
        "end_day".into(),
        "server".into(),
        "kvkname".into(),
        "start_day".into(),
        "联盟数量(原始)".into(),
        "对比联盟数".into(),
        "成员场均分析".into(),
        "成员均值算法说明".into(),
    ];
    let meta_row = vec![
        TableCell::Int(end_day),
        TableCell::Text(server.to_string()),
        TableCell::Text(detail.first().map(|r| field_str(r, "kvkname")).unwrap_or_default()),
        TableCell::Int(detail.first().map(|r| field_i64(r, "start_day")).unwrap_or(0)),
        TableCell::Int(detail.len() as i64),
        TableCell::Int(detail.len().min(8) as i64),
        TableCell::Text(if member_avg { "是".into() } else { "否".into() }),
        TableCell::Text("联盟成员均值表：对每名成员用 pid_detail+calculate_kills 得到赛季指标后，「赛季总击杀/总被击杀」为成员口径加总；各「成员平均*」为单列去一高一低后平均；成员≤2 不去极值。击杀比仅含有限数。联盟明细为 ServerDetail 联盟级 kil 等，与成员加总不可直接对比。".into()),
    ];
    write_typed_table(&mut workbook, "场次说明", &meta_headers, &[meta_row])?;
    write_typed_table_freeze(&mut workbook, "联盟横向对比", &header, &metric_rows, 1)?;

    let detail_headers = [
        "记录ID", "简称", "全名", "盟主", "当前战力", "赛季击杀", "赛季死亡(DI)", "初始战力", "初始击杀",
        "战力变化", "击杀变化", "档位", "场次类型", "服务器", "GID", "WID", "赛季战场名", "开始日", "结束日",
        "创建时间", "更新时间",
    ]
    .into_iter()
    .map(str::to_string)
    .collect::<Vec<_>>();
    let mut sorted = detail.clone();
    sorted.sort_by_key(|r| std::cmp::Reverse(field_i64(r, "power")));
    let detail_rows = sorted
        .iter()
        .map(|r| {
            vec![
                TableCell::Int(field_i64(r, "id")),
                TableCell::Text(field_str(r, "sname")),
                TableCell::Text(field_str(r, "fname")),
                TableCell::Text(field_str(r, "owner")),
                TableCell::Int(field_i64(r, "power")),
                TableCell::Int(field_i64(r, "kil")),
                TableCell::Int(field_i64(r, "di")),
                TableCell::Int(field_i64(r, "start_power")),
                TableCell::Int(field_i64(r, "start_kil")),
                TableCell::Int(field_i64(r, "c_power")),
                TableCell::Int(field_i64(r, "c_kil")),
                TableCell::Text(field_str(r, "grade")),
                TableCell::Text(field_str(r, "kind")),
                TableCell::Text(field_str(r, "server")),
                TableCell::Int(field_i64(r, "gid")),
                TableCell::Int(field_i64(r, "wid")),
                TableCell::Text(field_str(r, "kvkname")),
                TableCell::Int(field_i64(r, "start_day")),
                TableCell::Int(field_i64(r, "end_day")),
                TableCell::Text(field_str(r, "created_at")),
                TableCell::Text(field_str(r, "updated_at")),
            ]
        })
        .collect::<Vec<_>>();
    write_typed_table(&mut workbook, "联盟明细", &detail_headers, &detail_rows)?;

    if member_avg && !detail.is_empty() {
        let start_day = field_i64(&detail[0], "start_day");
        let season_end = field_i64(&detail[0], "end_day");
        crate::logln!("按 gid 拉取成员并计算场均（赛季 {start_day}～{season_end}）");
        let mut avg_rows = Vec::new();
        for row in &sorted {
            if stop_requested() {
                bail!("已停止");
            }
            crate::logln!("计算联盟成员均值 {}", field_str(row, "sname"));
            avg_rows.push(member_average_row(api, row, start_day, season_end).await);
        }
        let avg_headers = [
            "简称", "全称", "GID", "成员数", "赛季总击杀", "赛季总被击杀", "成员平均赛季击杀",
            "成员平均赛季被击杀", "成员平均击杀比", "成员平均活跃天数", "成员平均科技战力", "备注",
        ]
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
        write_table(&mut workbook, "联盟成员均值", &avg_headers, &avg_rows)?;
    }
    workbook.save(output)?;
    crate::logln!("赛季战场分析已导出: {}", output.display());
    Ok(())
}

pub async fn export_all_servers(api: &ApiClient, end_day: i64, output: &Path) -> Result<()> {
    let servers = list_servers(api, end_day).await?;
    let mut workbook = Workbook::new();
    let mut index_rows = Vec::new();
    for (kind, list) in &servers {
        for server in list {
            if stop_requested() {
                bail!("已停止");
            }
            crate::logln!("导出 {} {}", kind_cn(kind), server);
            let detail = server_detail(api, end_day, server).await?;
            let (header, rows) = horizontal_table(&detail, 8);
            write_typed_table_freeze(&mut workbook, &format!("{kind}_{server}"), &header, &rows, 1)?;
            index_rows.push(vec![
                TableCell::Text(kind.clone()),
                TableCell::Text(server.clone()),
                TableCell::Int(detail.len() as i64),
                TableCell::Text(detail.first().map(|r| field_str(r, "kvkname")).unwrap_or_default()),
            ]);
        }
    }
    write_typed_table(
        &mut workbook,
        "场次索引",
        &["场次类型".into(), "服务器".into(), "联盟数".into(), "战场名".into()],
        &index_rows,
    )?;
    workbook.save(output)?;
    crate::logln!("全场次赛季战场分析已导出: {} (共 {} 个服务器)", output.display(), index_rows.len());
    Ok(())
}
