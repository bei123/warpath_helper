use serde_json::Value;

use super::api::{field_i64, field_str};

const POWER_BAND: f64 = 50_000_000.0;
const ACTIVE_SCORE: f64 = 30.0;

/// 各战力对应的“正常一天”击杀/死亡参照，超出区间后按斜率外推。
const COMBAT_KNOTS: &[(f64, f64, f64)] = &[
    (150_000_000.0, 400.0, 800.0),
    (200_000_000.0, 600.0, 1000.0),
    (250_000_000.0, 800.0, 1200.0),
    (300_000_000.0, 1000.0, 1500.0),
    (350_000_000.0, 1200.0, 1800.0),
    (400_000_000.0, 1500.0, 2000.0),
    (450_000_000.0, 1800.0, 2200.0),
    (500_000_000.0, 2000.0, 2500.0),
];

#[derive(Clone, Debug)]
pub struct DailyStat {
    pub day: i64,
    pub kills: f64,
    pub deaths: f64,
    pub kill_ratio: Option<f64>,
    pub max_power: f64,
    pub power_growth: f64,
    pub battle_score: f64,
    pub tech_power: f64,
}

#[derive(Clone, Debug)]
pub struct UserSummary {
    pub nick: String,
    pub total_kills: f64,
    pub total_deaths: f64,
    pub kill_ratio: Option<f64>,
    pub active_days: i64,
    pub end_max_power: f64,
    pub power_group: String,
    pub avg_battle_score: f64,
    pub tech_power: f64,
    pub daily: Vec<DailyStat>,
}

fn band_start(max_power: f64) -> f64 {
    (max_power.max(0.0) / POWER_BAND).floor() * POWER_BAND
}

fn yi_text(power: f64) -> String {
    let yi = power / 100_000_000.0;
    if (yi - yi.round()).abs() < 1e-9 {
        format!("{}亿", yi.round() as i64)
    } else {
        format!("{yi:.1}亿")
    }
}

pub fn power_group_name(max_power: f64) -> String {
    let start = band_start(max_power);
    format!("{}-{}", yi_text(start), yi_text(start + POWER_BAND))
}

fn lerp(x: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    if (x1 - x0).abs() < f64::EPSILON {
        y0
    } else {
        y0 + (x - x0) * (y1 - y0) / (x1 - x0)
    }
}

fn expected_combat(power: f64) -> (f64, f64) {
    let knots = COMBAT_KNOTS;
    let power = power.max(1.0);
    let (x0, k0, d0, x1, k1, d1) = if power <= knots[0].0 {
        let a = knots[0];
        let b = knots[1];
        (a.0, a.1, a.2, b.0, b.1, b.2)
    } else if power >= knots[knots.len() - 1].0 {
        let a = knots[knots.len() - 2];
        let b = knots[knots.len() - 1];
        (a.0, a.1, a.2, b.0, b.1, b.2)
    } else {
        let idx = knots
            .windows(2)
            .position(|pair| pair[0].0 <= power && power <= pair[1].0)
            .unwrap_or(0);
        let a = knots[idx];
        let b = knots[idx + 1];
        (a.0, a.1, a.2, b.0, b.1, b.2)
    };
    (
        lerp(power, x0, k0, x1, k1).max(100.0),
        lerp(power, x0, d0, x1, d1).max(200.0),
    )
}

fn battle_score(kills: f64, deaths: f64, power: f64) -> f64 {
    let (expect_kills, expect_deaths) = expected_combat(power);
    let kill_part = (kills / expect_kills).min(1.0);
    let death_part = (deaths / expect_deaths).min(1.0);
    (75.0 * kill_part + 25.0 * death_part).min(100.0)
}

fn parse_day(day: i64) -> Option<chrono::NaiveDate> {
    let text = format!("{day:08}");
    chrono::NaiveDate::parse_from_str(&text, "%Y%m%d").ok()
}

fn calendar_span(start_day: i64, end_day: i64) -> i64 {
    match (parse_day(start_day), parse_day(end_day)) {
        (Some(start), Some(end)) if end >= start => (end - start).num_days() + 1,
        _ => 0,
    }
}

fn day_value(entry: &Value) -> i64 {
    field_i64(entry, "day")
}

fn valid_day(day: i64) -> bool {
    parse_day(day).is_some()
}

fn daily_stats(entry: &Value, prev: Option<&Value>) -> DailyStat {
    let mut kills = 0.0;
    let mut deaths = 0.0;
    let c_kills = field_i64(entry, "c_sumkill") as f64;
    let c_deaths = field_i64(entry, "c_die") as f64;
    if c_kills > 0.0 || c_deaths > 0.0 {
        kills = c_kills;
        deaths = c_deaths;
    } else if let Some(prev) = prev {
        kills = (field_i64(entry, "sumkill") - field_i64(prev, "sumkill")).max(0) as f64;
        deaths = (field_i64(entry, "die") - field_i64(prev, "die")).max(0) as f64;
    }
    let tech = entry
        .get("powers")
        .and_then(|p| p.get("tech"))
        .map(super::api::json_f64)
        .unwrap_or(0.0);
    let max_power = field_i64(entry, "maxpower") as f64;
    let prev_power = prev.map(|p| field_i64(p, "maxpower") as f64).unwrap_or(max_power);
    DailyStat {
        day: day_value(entry),
        kills,
        deaths,
        kill_ratio: if deaths > 0.0 { Some(kills / deaths) } else { None },
        max_power,
        power_growth: (max_power - prev_power).max(0.0),
        battle_score: battle_score(kills, deaths, max_power),
        tech_power: tech,
    }
}

fn summarize(daily: &[DailyStat], start_day: i64, end_day: i64) -> (f64, f64, Option<f64>, i64, f64, f64) {
    if daily.is_empty() {
        return (0.0, 0.0, None, 0, 0.0, 0.0);
    }
    let total_kills: f64 = daily.iter().map(|d| d.kills).sum();
    let total_deaths: f64 = daily.iter().map(|d| d.deaths).sum();
    let mut active_days = 0;
    let mut score_sum = 0.0;
    let mut tech = 0.0f64;
    for day in daily {
        if day.battle_score >= ACTIVE_SCORE {
            active_days += 1;
        }
        score_sum += day.battle_score;
        tech = tech.max(day.tech_power);
    }
    let span = calendar_span(start_day, end_day).max(daily.len() as i64) as f64;
    let ratio = if total_deaths > 0.0 { Some(total_kills / total_deaths) } else { None };
    (total_kills, total_deaths, ratio, active_days, score_sum / span, tech)
}

#[derive(Clone, Debug, Default)]
pub struct PidMapStats {
    pub failed: usize,
    pub partial: usize,
    pub empty: usize,
}

pub fn analyze_pid_map(data: &Value, start_day: i64, end_day: i64) -> Vec<UserSummary> {
    analyze_pid_map_with_stats(data, start_day, end_day).0
}

pub fn analyze_pid_map_with_stats(data: &Value, start_day: i64, end_day: i64) -> (Vec<UserSummary>, PidMapStats) {
    let Some(map) = data.as_object() else {
        return (Vec::new(), PidMapStats::default());
    };
    let mut users = Vec::new();
    let mut stats = PidMapStats::default();
    for info in map.values() {
        if info.get("error").is_some() || field_i64(info, "Code") != 0 {
            stats.failed += 1;
            continue;
        }
        if info.get("partial").and_then(Value::as_bool) == Some(true) {
            stats.partial += 1;
        }
        let Some(rows) = info.get("Data").and_then(Value::as_array) else {
            stats.failed += 1;
            continue;
        };
        let mut entries = rows.clone();
        entries.sort_by_key(day_value);
        let mut latest_nick = "Unknown".to_string();
        let mut latest_day = 0;
        let mut end_max_power: f64 = 0.0;
        let mut daily = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            let day = day_value(entry);
            if !field_str(entry, "nick").is_empty() && day > latest_day {
                latest_nick = field_str(entry, "nick");
                latest_day = day;
            }
            if valid_day(day) && start_day <= day && day <= end_day {
                let prev = if idx > 0 { Some(&entries[idx - 1]) } else { None };
                daily.push(daily_stats(entry, prev));
                end_max_power = end_max_power.max(field_i64(entry, "maxpower") as f64);
            }
        }
        if daily.is_empty() {
            stats.empty += 1;
            continue;
        }
        let (total_kills, total_deaths, kill_ratio, active_days, avg_battle_score, tech_power) =
            summarize(&daily, start_day, end_day);
        users.push(UserSummary {
            nick: latest_nick,
            total_kills,
            total_deaths,
            kill_ratio,
            active_days,
            end_max_power,
            power_group: power_group_name(end_max_power),
            avg_battle_score,
            tech_power,
            daily,
        });
    }
    (users, stats)
}

pub fn group_users(users: &[UserSummary]) -> Vec<(String, Vec<&UserSummary>)> {
    let mut groups: Vec<(String, Vec<&UserSummary>)> = Vec::new();
    for user in users {
        if let Some((_, members)) = groups.iter_mut().find(|(name, _)| name == &user.power_group) {
            members.push(user);
        } else {
            groups.push((user.power_group.clone(), vec![user]));
        }
    }
    groups.sort_by(|a, b| {
        let pa = a.1.first().map(|u| u.end_max_power).unwrap_or(0.0);
        let pb = b.1.first().map(|u| u.end_max_power).unwrap_or(0.0);
        pa.partial_cmp(&pb).unwrap_or(std::cmp::Ordering::Equal)
    });
    groups
}

pub fn trimmed_mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    if values.len() <= 2 {
        return Some(values.iter().sum::<f64>() / values.len() as f64);
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let trimmed = &sorted[1..sorted.len() - 1];
    Some(trimmed.iter().sum::<f64>() / trimmed.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn analyzes_daily_delta_and_activity() {
        let data = json!({
            "1": {
                "Code": 0,
                "Data": [
                    {"day": 20260701, "nick": "甲", "sumkill": 100, "die": 50, "c_sumkill": 0, "c_die": 0, "maxpower": 520000000, "power_growth": 0, "powers": {"tech": 10}},
                    {"day": 20260702, "nick": "甲", "sumkill": 2500, "die": 900, "c_sumkill": 2400, "c_die": 850, "maxpower": 530000000, "power_growth": 6000000, "powers": {"tech": 20}}
                ]
            }
        });
        let users = analyze_pid_map(&data, 20260701, 20260702);
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].nick, "甲");
        assert_eq!(users[0].total_kills, 2400.0);
        assert_eq!(users[0].total_deaths, 850.0);
        assert_eq!(users[0].power_group, "5亿-5.5亿");
        assert_eq!(users[0].active_days, 1);
        assert!(users[0].avg_battle_score > 30.0);
        assert!(users[0].avg_battle_score < 60.0);
    }

    #[test]
    fn missing_days_count_as_zero_activity() {
        let data = json!({
            "1": {
                "Code": 0,
                "Data": [
                    {"day": 20260701, "nick": "甲", "sumkill": 100, "die": 50, "c_sumkill": 2000, "c_die": 2500, "maxpower": 500000000, "powers": {"tech": 10}},
                    {"day": 20260703, "nick": "甲", "sumkill": 4000, "die": 3000, "c_sumkill": 2000, "c_die": 2500, "maxpower": 500000000, "powers": {"tech": 10}}
                ]
            }
        });
        let users = analyze_pid_map(&data, 20260701, 20260703);
        assert_eq!(users[0].active_days, 2);
        assert!((users[0].avg_battle_score - 200.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn counts_failed_and_partial_members() {
        let data = json!({
            "1": {"error": "获取数据失败"},
            "2": {"Code": 0, "partial": true, "Data": [
                {"day": 20260701, "nick": "乙", "sumkill": 100, "die": 50, "c_sumkill": 10, "c_die": 5, "maxpower": 100000000, "powers": {"tech": 1}}
            ]},
            "3": {"Code": 0, "Data": []}
        });
        let (users, stats) = analyze_pid_map_with_stats(&data, 20260701, 20260702);
        assert_eq!(users.len(), 1);
        assert_eq!(stats.failed, 1);
        assert_eq!(stats.partial, 1);
        assert_eq!(stats.empty, 1);
    }

    #[test]
    fn battle_score_scales_with_power() {
        let low = battle_score(800.0, 0.0, 150_000_000.0);
        let high = battle_score(800.0, 0.0, 500_000_000.0);
        assert!(low > high);
        assert_eq!(battle_score(2000.0, 2500.0, 500_000_000.0), 100.0);
        assert!(battle_score(2000.0, 0.0, 500_000_000.0) >= ACTIVE_SCORE);
        assert!(battle_score(0.0, 2500.0, 500_000_000.0) < ACTIVE_SCORE);
    }

    #[test]
    fn power_groups_follow_actual_power() {
        assert_eq!(power_group_name(93_713_321.0), "0.5亿-1亿");
        assert_eq!(power_group_name(150_000_000.0), "1.5亿-2亿");
        assert_eq!(power_group_name(499_999_999.0), "4.5亿-5亿");
        assert_eq!(power_group_name(500_000_000.0), "5亿-5.5亿");
        assert_eq!(power_group_name(938_438_221.0), "9亿-9.5亿");
        assert_eq!(power_group_name(1_208_599_474.0), "12亿-12.5亿");
    }

    #[test]
    fn expected_combat_scales_beyond_old_table() {
        let (kill_5, death_5) = expected_combat(500_000_000.0);
        let (kill_9, death_9) = expected_combat(900_000_000.0);
        assert_eq!((kill_5, death_5), (2000.0, 2500.0));
        assert!(kill_9 > kill_5);
        assert!(death_9 > death_5);
        let (kill_low, _) = expected_combat(80_000_000.0);
        assert!(kill_low < 400.0);
        assert!(kill_low >= 100.0);
    }

    #[test]
    fn trimmed_mean_drops_extremes() {
        assert_eq!(trimmed_mean(&[1.0, 2.0, 3.0, 100.0]), Some(2.5));
        assert_eq!(trimmed_mean(&[4.0, 8.0]), Some(6.0));
    }
}
