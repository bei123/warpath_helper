#![windows_subsystem = "windows"]

use anyhow::{Result, bail};
use clap::Parser;
use std::io::{self, Write};
use std::thread;
use std::time::Duration;
use std::path::PathBuf;
use warpath_helper::background::{BackgroundWindow, locate_game};
use warpath_helper::bot::{Bot, ReserveBudget};
use warpath_helper::control::{attach_parent_console, claim_instance, flush_stdio, release_mouse, reset_stop, watch_ui_stdin};
use warpath_helper::data::{DataArgs, run_data};
use warpath_helper::cake::{self, CakeArgs};
use warpath_helper::quiz::{self, QuizArgs};
use warpath_helper::frame::load_bgr;
use warpath_helper::host::{
    self, Host, activate_window, ensure_click_access, init_dpi, probe_access, set_host, wait_for_foreground, window_title,
};
use warpath_helper::paths::{project_root, sample_path};
use warpath_helper::vision::{Stats, Vision, DEFAULT_TARGET};
use warpath_helper::{elogln, logln};

#[derive(Parser, Debug)]
struct Args {
    #[arg(long)]
    test: bool,
    #[arg(long)]
    probe: bool,
    #[arg(long, help = "持续训练和进攻")]
    r#loop: bool,
    #[arg(long, help = "指定轮数，0 只识别")]
    rounds: Option<i32>,
    #[arg(long)]
    manual: bool,
    #[arg(long, help = "实验性后台截图和窗口消息点击")]
    background: bool,
    #[arg(long, help = "后台模式使用带超时的同步窗口消息")]
    bg_sync: bool,
    #[arg(long, help = "后台点击时短暂移动系统光标，随后恢复")]
    bg_cursor: bool,
    #[arg(long, help = "指定指挥官完整昵称，不含联盟前缀")]
    target: Option<String>,
    #[arg(long, help = "保留的预备役人数，默认不限制")]
    keep: Option<i32>,
    #[arg(long, help = "等前两队均为 0/102 后才开始补兵")]
    wait_empty: bool,
    #[arg(long, help = "运行公会数据分析")]
    data: bool,
    #[arg(long, help = "数据分析模式: single / multi / all / kvk / seasons / servers")]
    data_mode: Option<String>,
    #[arg(long)]
    gid: Option<i64>,
    #[arg(long)]
    gids: Option<String>,
    #[arg(long)]
    current_date: Option<String>,
    #[arg(long)]
    start_date: Option<String>,
    #[arg(long)]
    end_date: Option<String>,
    #[arg(long)]
    output_dir: Option<PathBuf>,
    #[arg(long, default_value_t = 1)]
    wid: i64,
    #[arg(long)]
    end_day: Option<i64>,
    #[arg(long)]
    server: Option<String>,
    #[arg(long)]
    all_servers: bool,
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    member_avg: bool,
    #[arg(long, default_value_t = 10)]
    max_concurrent: usize,
    #[arg(long, default_value_t = 3)]
    max_retries: u32,
    #[arg(long, default_value_t = 2)]
    retry_delay: u64,
    #[arg(long, help = "识别当前联盟竞答画面")]
    quiz: bool,
    #[arg(long, help = "持续识别联盟竞答，直到停止")]
    quiz_loop: bool,
    #[arg(long, help = "识别到答案后点击对应选项")]
    quiz_click: bool,
    #[arg(long, help = "从图片识别联盟竞答")]
    quiz_image: Option<PathBuf>,
    #[arg(long, help = "在题库中搜索关键词")]
    quiz_search: Option<String>,
    #[arg(long, help = "重新下载联盟竞答题库")]
    quiz_update: bool,
    #[arg(long, help = "同步共享竞答题库")]
    quiz_sync: bool,
    #[arg(long, help = "识别蛋糕区域")]
    cake: bool,
    #[arg(long, help = "持续识别蛋糕，直到停止")]
    cake_loop: bool,
    #[arg(long, help = "识别到蛋糕后点击")]
    cake_click: bool,
    #[arg(long, help = "框选蛋糕检测区域")]
    cake_select: bool,
    #[arg(long, help = "截取蛋糕模板 1/2/3")]
    cake_template: Option<u8>,
    #[arg(long, help = "从图片识别蛋糕")]
    cake_image: Option<PathBuf>,
}

fn main() {
    attach_parent_console();
    reset_stop();
    let result = run();
    release_mouse();
    if let Err(err) = result {
        let message = err.to_string();
        if message.contains("已停止") {
            logln!("{message}");
            return;
        }
        elogln!("{message}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args = Args::parse();
    if args.quiz || args.quiz_loop || args.quiz_image.is_some() || args.quiz_search.is_some() || args.quiz_update || args.quiz_sync {
        return quiz::run(QuizArgs {
            once: args.quiz && !args.quiz_loop,
            watch: args.quiz_loop,
            click: args.quiz_click,
            image: args.quiz_image,
            search: args.quiz_search,
            update: args.quiz_update,
        });
    }
    if args.cake || args.cake_loop || args.cake_click || args.cake_select || args.cake_template.is_some() || args.cake_image.is_some() {
        return cake::run(CakeArgs {
            watch: args.cake_loop || args.cake_click,
            click: args.cake_click,
            select: args.cake_select,
            template: args.cake_template,
            image: args.cake_image,
        });
    }
    if args.data {
        let mode = args.data_mode.clone().unwrap_or_else(|| "single".into());
        return run_data(DataArgs {
            mode,
            gid: args.gid,
            gids: args.gids,
            current_date: args.current_date,
            start_date: args.start_date,
            end_date: args.end_date,
            output_dir: args.output_dir,
            wid: args.wid,
            end_day: args.end_day,
            server: args.server,
            all_servers: args.all_servers,
            member_avg: args.member_avg,
            max_concurrent: args.max_concurrent,
            max_retries: args.max_retries,
            retry_delay: args.retry_delay,
        });
    }
    init_dpi();
    let mut vision = Vision::load()?;
    if args.test {
        for i in 1..6 {
            let frame = load_bgr(&sample_path(&project_root(), &format!("image({i}).webp")))?;
            let mut stats = Stats::default();
            let state = vision.inspect(&frame, &mut stats, false)?;
            logln!("{i} {:?}", state.points);
        }
        return Ok(());
    }
    claim_instance()?;
    warpath_helper::control::claim_game_instance()?;
    watch_ui_stdin();
    if args.bg_sync && !args.background {
        bail!("--bg-sync 需配合 --background");
    }
    if args.bg_cursor && !args.background {
        bail!("--bg-cursor 需配合 --background");
    }
    let target = args.target.as_deref().map(str::trim).filter(|name| !name.is_empty()).unwrap_or(DEFAULT_TARGET);
    vision.configure_target(target)?;
    if args.keep.is_some_and(|v| v < 0) {
        bail!("预备役下限不能为负数");
    }
    let mut rounds = args.rounds;
    if !args.probe && !args.r#loop && rounds.is_none() && args.keep.is_none() {
        print!("回车持续循环训练和进攻，输入正整数指定轮数，0 只识别：");
        io::stdout().flush()?;
        let mut value = String::new();
        io::stdin().read_line(&mut value)?;
        let value = value.trim();
        if !value.is_empty() && !value.chars().all(|c| c.is_ascii_digit()) {
            bail!("请输入非负整数");
        }
        rounds = if value.is_empty() { None } else { Some(value.parse()?) };
    }
    if rounds.is_some_and(|v| v < 0) {
        bail!("轮数不能为负数");
    }
    let hwnd = locate_game()?;
    if args.background {
        logln!("后台模式，保持窗口非最小化，按住 F10 或在界面中停止");
        if !args.probe {
            ensure_click_access(hwnd)?;
        }
    } else {
        logln!("已找到战火勋章窗口，按住 F10 或在界面中停止");
        if activate_window(hwnd).is_err() {
            logln!("未能自动切到前台，请在 5 秒内点一下游戏窗口");
            wait_for_foreground(hwnd, 5)?;
        }
        probe_access(false, hwnd)?;
        if !args.probe {
            ensure_click_access(hwnd)?;
        }
    }
    let title = window_title(hwnd);
    if !title.contains("战火勋章") {
        bail!("请切到游戏");
    }
    let mut host = Host::new(hwnd)?;
    let mut bg = BackgroundWindow::new(hwnd)?;
    if args.background {
        bg.sync = args.bg_sync;
        bg.align_cursor = args.bg_cursor;
        if args.bg_cursor {
            logln!("光标辅助模式，3 秒后开始，请勿移动或点击鼠标");
            thread::sleep(Duration::from_secs(3));
        }
        host.background_input = true;
        host.bounds = [0, 0, bg.size.0, bg.size.1];
    }
    host.background = Some(bg);
    set_host(host);
    let mut bot = Bot::new(vision);
    if let Some(keep) = args.keep {
        bot.budget = Some(ReserveBudget::new(keep));
    }
    if args.probe && args.background {
        bot.background_probe()?;
    } else if args.probe {
        host::with_host(|h| probe_access(true, h.hwnd))?;
        let (state, _) = {
            let frame = host::with_host(|h| h.capture())?;
            let mut stats = Stats::default();
            (bot.vision.inspect(&frame, &mut stats, false)?, stats)
        };
        let Some(pos) = state.get("open") else {
            bail!("未识别到编制，请回到海军地图");
        };
        host::with_host(|h| {
            logln!("窗口 {:?} 编制 {:?} 目标屏幕坐标 {:?}", h.bounds, pos, (h.bounds[0] + pos.0, h.bounds[1] + pos.1));
            Ok::<_, anyhow::Error>(())
        })?;
        ensure_click_access(hwnd)?;
        let actual = host::with_host(|h| h.move_checked(pos))?;
        logln!("实际屏幕坐标 {:?} 未点击", actual);
    } else if rounds.is_none() || rounds.unwrap() > 0 {
        bot.cycle(rounds.map(|v| v as u32), args.wait_empty, args.manual)?;
    } else {
        let frame = host::with_host(|h| h.capture())?;
        let mut stats = Stats::default();
        logln!("{:?}", bot.vision.inspect(&frame, &mut stats, false)?.points);
        if let Some(budget) = &mut bot.budget {
            budget.refresh()?;
        }
    }
    flush_stdio();
    Ok(())
}
