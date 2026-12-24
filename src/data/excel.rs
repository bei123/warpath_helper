use anyhow::Result;
use rust_xlsxwriter::{Chart, ChartType, ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook, Worksheet};
use serde_json::Value;
use std::path::Path;

use super::analyze::{UserSummary, group_users};
use super::api::{field_i64, field_str};
use std::collections::BTreeMap;

fn header_format() -> Format {
    Format::new()
        .set_bold()
        .set_font_color("#FFFFFF")
        .set_background_color("#4F81BD")
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin)
}

fn content_format() -> Format {
    Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin)
        .set_num_format("0.00")
}

fn alternate_format() -> Format {
    content_format().set_background_color("#DCE6F1")
}

fn date_format() -> Format {
    content_format().set_num_format("yyyy-mm-dd")
}

fn row_format(row: u32) -> Format {
    if row % 2 == 0 {
        alternate_format()
    } else {
        content_format()
    }
}

fn write_headers(sheet: &mut Worksheet, headers: &[&str]) -> Result<()> {
    let fmt = header_format();
    for (col, name) in headers.iter().enumerate() {
        sheet.write_with_format(0, col as u16, *name, &fmt)?;
    }
    sheet.set_freeze_panes(1, 0)?;
    Ok(())
}

fn set_widths(sheet: &mut Worksheet, widths: &[f64]) -> Result<()> {
    for (col, width) in widths.iter().enumerate() {
        sheet.set_column_width(col as u16, *width)?;
    }
    Ok(())
}

fn excel_date(day: i64) -> Result<ExcelDateTime> {
    let text = format!("{day:08}");
    let year: u16 = text[0..4].parse()?;
    let month: u8 = text[4..6].parse()?;
    let day: u8 = text[6..8].parse()?;
    Ok(ExcelDateTime::from_ymd(year, month, day)?)
}

fn day_text(day: i64) -> String {
    let text = format!("{day:08}");
    format!("{}-{}-{}", &text[0..4], &text[4..6], &text[6..8])
}

fn write_ratio(sheet: &mut Worksheet, row: u32, col: u16, value: Option<f64>, fmt: &Format) -> Result<()> {
    match value {
        Some(v) if v.is_finite() => {
            sheet.write_with_format(row, col, v, fmt)?;
        }
        _ => {
            sheet.write_with_format(row, col, "", fmt)?;
        }
    }
    Ok(())
}

pub fn export_all_guilds(path: &Path, rows: &[Value]) -> Result<()> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    let headers = ["区", "联盟id", "联盟简称", "联盟名称", "盟主", "联盟总战力"];
    let header_fmt = Format::new()
        .set_bold()
        .set_font_color("#FFFFFF")
        .set_background_color("#4F81BD")
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_fmt = Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin)
        .set_border_color("#CCCCCC");
    let header_border = header_fmt
        .clone()
        .set_border(FormatBorder::Thin)
        .set_border_color("#CCCCCC");
    for (col, name) in headers.iter().enumerate() {
        sheet.write_with_format(0, col as u16, *name, &header_border)?;
    }
    for (idx, row) in rows.iter().enumerate() {
        let r = (idx + 1) as u32;
        sheet.write_with_format(r, 0, field_i64(row, "wid"), &cell_fmt)?;
        sheet.write_with_format(r, 1, field_i64(row, "gid"), &cell_fmt)?;
        sheet.write_with_format(r, 2, field_str(row, "sname"), &cell_fmt)?;
        sheet.write_with_format(r, 3, field_str(row, "fname"), &cell_fmt)?;
        sheet.write_with_format(r, 4, field_str(row, "owner"), &cell_fmt)?;
        sheet.write_with_format(r, 5, field_i64(row, "power"), &cell_fmt)?;
    }
    sheet.autofit();
    workbook.save(path)?;
    Ok(())
}

pub fn export_guild_report(path: &Path, users: &[UserSummary]) -> Result<()> {
    let mut workbook = Workbook::new();
    write_overview(&mut workbook, users)?;
    write_daily(&mut workbook, users)?;
    write_power_groups(&mut workbook, users)?;
    add_charts(&mut workbook, users)?;
    workbook.save(path)?;
    Ok(())
}

fn write_overview(workbook: &mut Workbook, users: &[UserSummary]) -> Result<()> {
    let sheet = workbook.add_worksheet();
    sheet.set_name("用户总览")?;
    let headers = [
        "用户",
        "赛季总击杀数",
        "赛季总被击杀数",
        "赛季击杀/被击杀比",
        "活跃天数",
        "结束时的最高战力",
        "战力组别",
        "平均战斗活跃度",
        "科技战力",
    ];
    write_headers(sheet, &headers)?;
    for (idx, user) in users.iter().enumerate() {
        let r = (idx + 1) as u32;
        let fmt = row_format(r);
        sheet.write_with_format(r, 0, user.nick.as_str(), &fmt)?;
        sheet.write_with_format(r, 1, user.total_kills, &fmt)?;
        sheet.write_with_format(r, 2, user.total_deaths, &fmt)?;
        write_ratio(sheet, r, 3, user.kill_ratio, &fmt)?;
        sheet.write_with_format(r, 4, user.active_days, &fmt)?;
        sheet.write_with_format(r, 5, user.end_max_power, &fmt)?;
        sheet.write_with_format(r, 6, user.power_group.as_str(), &fmt)?;
        sheet.write_with_format(r, 7, user.avg_battle_score, &fmt)?;
        sheet.write_with_format(r, 8, user.tech_power, &fmt)?;
    }
    sheet.autofit();
    set_widths(sheet, &[22.0, 16.0, 16.0, 18.0, 12.0, 18.0, 14.0, 16.0, 16.0])?;
    Ok(())
}

fn write_daily(workbook: &mut Workbook, users: &[UserSummary]) -> Result<()> {
    let sheet = workbook.add_worksheet();
    sheet.set_name("每日统计")?;
    let headers = ["用户", "日期", "当天击杀", "当天死亡", "当天击杀比", "当天最高战力", "科技战力"];
    write_headers(sheet, &headers)?;
    let content = content_format();
    let dates = date_format();
    let mut row = 1u32;
    for user in users {
        let start = row;
        for day in &user.daily {
            let fmt = row_format(row);
            sheet.write_datetime_with_format(row, 1, &excel_date(day.day)?, &dates)?;
            sheet.write_with_format(row, 2, day.kills, &fmt)?;
            sheet.write_with_format(row, 3, day.deaths, &fmt)?;
            write_ratio(sheet, row, 4, day.kill_ratio, &fmt)?;
            sheet.write_with_format(row, 5, day.max_power, &fmt)?;
            sheet.write_with_format(row, 6, day.tech_power, &fmt)?;
            row += 1;
        }
        if row == start {
            continue;
        }
        if row - 1 > start {
            sheet.merge_range(start, 0, row - 1, 0, user.nick.as_str(), &content)?;
        } else {
            sheet.write_with_format(start, 0, user.nick.as_str(), &content)?;
        }
    }
    sheet.autofit();
    set_widths(sheet, &[22.0, 12.0, 14.0, 14.0, 14.0, 18.0, 16.0])?;
    Ok(())
}

fn write_power_groups(workbook: &mut Workbook, users: &[UserSummary]) -> Result<()> {
    let content = content_format();
    for (group, members) in group_users(users) {
        let sheet = workbook.add_worksheet();
        let name: String = group.chars().take(31).collect();
        sheet.set_name(&name)?;
        let headers = ["用户", "日期", "当天击杀", "当天死亡", "赛季总击杀", "赛季总死亡", "活跃天数"];
        write_headers(sheet, &headers)?;
        let mut row = 1u32;
        for user in members {
            let start = row;
            for (idx, day) in user.daily.iter().enumerate() {
                let fmt = row_format(row);
                sheet.write_with_format(row, 1, day_text(day.day), &fmt)?;
                sheet.write_with_format(row, 2, day.kills, &fmt)?;
                sheet.write_with_format(row, 3, day.deaths, &fmt)?;
                if idx + 1 == user.daily.len() {
                    sheet.write_with_format(row, 4, user.total_kills, &fmt)?;
                    sheet.write_with_format(row, 5, user.total_deaths, &fmt)?;
                    sheet.write_with_format(row, 6, user.active_days, &fmt)?;
                } else {
                    sheet.write_with_format(row, 4, "", &fmt)?;
                    sheet.write_with_format(row, 5, "", &fmt)?;
                    sheet.write_with_format(row, 6, "", &fmt)?;
                }
                row += 1;
            }
            if row == start {
                continue;
            }
            if row - 1 > start {
                sheet.merge_range(start, 0, row - 1, 0, user.nick.as_str(), &content)?;
            } else {
                sheet.write_with_format(start, 0, user.nick.as_str(), &content)?;
            }
        }
        sheet.autofit();
        set_widths(sheet, &[22.0, 12.0, 14.0, 14.0, 14.0, 14.0, 12.0])?;
    }
    Ok(())
}

fn count_bins(values: impl IntoIterator<Item = f64>, edges: &[(f64, f64, &'static str)]) -> Vec<(&'static str, u32)> {
    let mut counts = vec![0u32; edges.len()];
    for value in values {
        if let Some(idx) = edges.iter().position(|(min, max, _)| value >= *min && value < *max) {
            counts[idx] += 1;
        }
    }
    edges.iter().map(|(_, _, label)| *label).zip(counts).collect()
}

fn count_format() -> Format {
    Format::new()
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_border(FormatBorder::Thin)
        .set_num_format("0")
}

fn write_chart_table<S: AsRef<str>>(
    sheet: &mut Worksheet,
    col: u16,
    header_label: &str,
    header_value: &str,
    rows: &[(S, u32)],
) -> Result<u32> {
    let header = header_format();
    let label = content_format();
    let count = count_format();
    sheet.write_with_format(0, col, header_label, &header)?;
    sheet.write_with_format(0, col + 1, header_value, &header)?;
    for (idx, (name, value)) in rows.iter().enumerate() {
        let row = (idx + 1) as u32;
        sheet.write_with_format(row, col, name.as_ref(), &label)?;
        sheet.write_with_format(row, col + 1, *value, &count)?;
    }
    Ok(rows.len() as u32)
}

fn column_chart(title: &str, x_name: &str, y_name: &str, sheet: &str, last: u32, cat_col: u16, val_col: u16) -> Chart {
    let mut chart = Chart::new(ChartType::Column);
    chart
        .add_series()
        .set_categories((sheet, 1, cat_col, last, cat_col))
        .set_values((sheet, 1, val_col, last, val_col))
        .set_name(y_name);
    chart.title().set_name(title);
    chart.x_axis().set_name(x_name);
    chart.y_axis().set_name(y_name);
    chart.y_axis().set_num_format("0");
    chart.legend().set_hidden();
    chart.set_width(640);
    chart.set_height(320);
    chart
}

fn add_charts(workbook: &mut Workbook, users: &[UserSummary]) -> Result<()> {
    if users.is_empty() {
        return Ok(());
    }

    let kill_bins = count_bins(
        users.iter().map(|u| u.total_kills),
        &[
            (0.0, 1.0, "0"),
            (1.0, 10_000.0, "1-9999"),
            (10_000.0, 30_000.0, "1万-3万"),
            (30_000.0, 60_000.0, "3万-6万"),
            (60_000.0, 100_000.0, "6万-10万"),
            (100_000.0, 150_000.0, "10万-15万"),
            (150_000.0, f64::INFINITY, "15万以上"),
        ],
    );
    let mut ratio_bins = count_bins(
        users.iter().filter_map(|u| u.kill_ratio.filter(|v| v.is_finite())),
        &[
            (0.0, 0.5, "<0.5"),
            (0.5, 1.0, "0.5-1.0"),
            (1.0, 1.5, "1.0-1.5"),
            (1.5, 2.0, "1.5-2.0"),
            (2.0, 3.0, "2.0-3.0"),
            (3.0, f64::INFINITY, "≥3.0"),
        ],
    );
    let no_death = users.iter().filter(|u| u.kill_ratio.is_none()).count() as u32;
    if no_death > 0 {
        ratio_bins.push(("无死亡", no_death));
    }
    let active_bins = count_bins(
        users.iter().map(|u| u.active_days as f64),
        &[
            (0.0, 1.0, "0天"),
            (1.0, 3.0, "1-2天"),
            (3.0, 5.0, "3-4天"),
            (5.0, 7.0, "5-6天"),
            (7.0, 9.0, "7-8天"),
            (9.0, f64::INFINITY, "9天以上"),
        ],
    );
    let mut power_counts: Vec<(String, u32)> = group_users(users)
        .into_iter()
        .map(|(name, members)| (name, members.len() as u32))
        .collect();
    if power_counts.is_empty() {
        power_counts.push(("未分组".into(), users.len() as u32));
    }

    let mut daily_totals: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
    for user in users {
        for day in &user.daily {
            let entry = daily_totals.entry(day.day).or_insert((0.0, 0.0));
            entry.0 += day.kills;
            entry.1 += day.deaths;
        }
    }

    let scatter: Vec<(f64, f64)> = users
        .iter()
        .filter_map(|u| u.kill_ratio.filter(|v| v.is_finite()).map(|ratio| (u.end_max_power, ratio)))
        .collect();

    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("图表数据")?;
        let kill_last = write_chart_table(sheet, 0, "击杀区间", "人数", &kill_bins)?;
        let ratio_last = write_chart_table(sheet, 3, "击杀比区间", "人数", &ratio_bins)?;
        let active_last = write_chart_table(sheet, 6, "活跃天数", "人数", &active_bins)?;
        let power_last = write_chart_table(sheet, 9, "战力组别", "人数", &power_counts)?;

        let header = header_format();
        let content = content_format();
        let dates = date_format();
        let power_fmt = count_format();
        sheet.write_with_format(0, 12, "最高战力", &header)?;
        sheet.write_with_format(0, 13, "击杀比", &header)?;
        for (idx, (power, ratio)) in scatter.iter().enumerate() {
            let row = (idx + 1) as u32;
            sheet.write_with_format(row, 12, *power, &power_fmt)?;
            sheet.write_with_format(row, 13, *ratio, &content)?;
        }
        sheet.write_with_format(0, 15, "日期", &header)?;
        sheet.write_with_format(0, 16, "联盟当天击杀", &header)?;
        sheet.write_with_format(0, 17, "联盟当天死亡", &header)?;
        for (idx, (day, (kills, deaths))) in daily_totals.iter().enumerate() {
            let row = (idx + 1) as u32;
            sheet.write_datetime_with_format(row, 15, &excel_date(*day)?, &dates)?;
            sheet.write_with_format(row, 16, *kills, &power_fmt)?;
            sheet.write_with_format(row, 17, *deaths, &power_fmt)?;
        }
        sheet.set_hidden(true);

        let chart1 = column_chart("用户击杀数分布", "击杀区间", "人数", "图表数据", kill_last, 0, 1);
        workbook.worksheet_from_name("用户总览")?.insert_chart(1, 10, &chart1)?;

        let chart3 = column_chart("用户击杀比分布", "击杀比区间", "人数", "图表数据", ratio_last, 3, 4);
        workbook.worksheet_from_name("用户总览")?.insert_chart(19, 10, &chart3)?;

        if !scatter.is_empty() {
            let last = scatter.len() as u32;
            let mut chart4 = Chart::new(ChartType::Scatter);
            chart4
                .add_series()
                .set_name("成员")
                .set_categories(("图表数据", 1, 12, last, 12))
                .set_values(("图表数据", 1, 13, last, 13));
            chart4.title().set_name("战力与击杀效率关系");
            chart4.x_axis().set_name("最高战力");
            chart4.y_axis().set_name("击杀比");
            chart4.x_axis().set_num_format("#,##0");
            chart4.y_axis().set_num_format("0.00");
            chart4.legend().set_hidden();
            chart4.set_width(640);
            chart4.set_height(320);
            workbook.worksheet_from_name("用户总览")?.insert_chart(37, 10, &chart4)?;
        }

        let chart5 = column_chart("用户活跃度分析", "活跃天数", "人数", "图表数据", active_last, 6, 7);
        workbook.worksheet_from_name("用户总览")?.insert_chart(55, 10, &chart5)?;

        let chart6 = column_chart("用户战力分布", "战力组别", "人数", "图表数据", power_last, 9, 10);
        workbook.worksheet_from_name("用户总览")?.insert_chart(73, 10, &chart6)?;

        if !daily_totals.is_empty() {
            let last = daily_totals.len() as u32;
            let mut chart2 = Chart::new(ChartType::Line);
            chart2
                .add_series()
                .set_name("图表数据!$Q$1")
                .set_categories(("图表数据", 1, 15, last, 15))
                .set_values(("图表数据", 1, 16, last, 16));
            chart2
                .add_series()
                .set_name("图表数据!$R$1")
                .set_categories(("图表数据", 1, 15, last, 15))
                .set_values(("图表数据", 1, 17, last, 17));
            chart2.title().set_name("每日击杀与被击杀趋势");
            chart2.x_axis().set_name("日期");
            chart2.y_axis().set_name("数量");
            chart2.y_axis().set_num_format("#,##0");
            chart2.set_width(640);
            chart2.set_height(320);
            workbook.worksheet_from_name("每日统计")?.insert_chart(1, 8, &chart2)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub enum TableCell {
    Text(String),
    Int(i64),
    Float(f64),
}

impl From<String> for TableCell {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for TableCell {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}

impl From<i64> for TableCell {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<f64> for TableCell {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

pub fn write_table(workbook: &mut Workbook, name: &str, headers: &[String], rows: &[Vec<String>]) -> Result<()> {
    let typed = rows
        .iter()
        .map(|row| row.iter().cloned().map(TableCell::from).collect())
        .collect::<Vec<Vec<TableCell>>>();
    write_typed_table(workbook, name, headers, &typed)
}

pub fn write_typed_table(
    workbook: &mut Workbook,
    name: &str,
    headers: &[String],
    rows: &[Vec<TableCell>],
) -> Result<()> {
    let sheet = workbook.add_worksheet();
    let safe: String = name.chars().take(31).collect();
    sheet.set_name(&safe)?;
    let header_refs: Vec<&str> = headers.iter().map(String::as_str).collect();
    write_headers(sheet, &header_refs)?;
    for (idx, row) in rows.iter().enumerate() {
        let r = (idx + 1) as u32;
        let fmt = row_format(r);
        for (col, value) in row.iter().enumerate() {
            match value {
                TableCell::Text(text) => {
                    sheet.write_with_format(r, col as u16, text.as_str(), &fmt)?;
                }
                TableCell::Int(number) => {
                    sheet.write_with_format(r, col as u16, *number, &fmt)?;
                }
                TableCell::Float(number) => {
                    sheet.write_with_format(r, col as u16, *number, &fmt)?;
                }
            }
        }
    }
    sheet.autofit();
    Ok(())
}

pub fn write_typed_table_freeze(
    workbook: &mut Workbook,
    name: &str,
    headers: &[String],
    rows: &[Vec<TableCell>],
    freeze_col: u16,
) -> Result<()> {
    write_typed_table(workbook, name, headers, rows)?;
    let safe: String = name.chars().take(31).collect();
    workbook.worksheet_from_name(&safe)?.set_freeze_panes(1, freeze_col)?;
    Ok(())
}
