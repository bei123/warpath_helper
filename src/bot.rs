use crate::frame::{Bgr, save_png};
use crate::host::with_host;
use crate::paths::project_root;
use crate::reserve;
use crate::vision::{Stats, Vision, full};
use anyhow::{Result, bail};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct Bot {
    pub vision: Vision,
    pub budget: Option<ReserveBudget>,
}

pub struct ReserveBudget {
    pub floor: i32,
    pub remaining: i32,
}

impl ReserveBudget {
    pub fn new(floor: i32) -> Self {
        Self { floor, remaining: 0 }
    }

    pub fn refresh(&mut self) -> Result<()> {
        let mut last = None;
        for _ in 0..6 {
            let frame = with_host(|h| h.capture())?;
            if let Some(value) = reserve::read(&frame)? {
                if last == Some(value) {
                    let (stock, margin) = value;
                    self.remaining = stock - margin - self.floor;
                    crate::logln!("预备役显示 {stock}，保留 {}，显示误差预留 {margin}", self.floor);
                    if self.remaining < 102 {
                        bail!("库存已达下限或不足以再安全训练一队，停止");
                    }
                    return Ok(());
                }
                last = Some(value);
            }
            with_host(|h| h.wait(0.4))?;
        }
        bail!("无法稳定读取预备役库存，已停止");
    }
}

impl Bot {
    pub fn new(vision: Vision) -> Self {
        Self { vision, budget: None }
    }

    fn capture(&self) -> Result<Bgr> {
        let mut retry = crate::recovery::Recovery::default();
        loop {
            match with_host(|h| h.capture()) {
                Ok(frame) => return Ok(frame),
                Err(err) => retry.pause("海军截图", err, || with_host(|h| h.check().is_err()))?,
            }
        }
    }

    fn screen(&self, panel_only: bool) -> Result<(crate::vision::State, Stats)> {
        let mut stats = Stats::default();
        let frame = self.capture()?;
        let state = self.vision.inspect(&frame, &mut stats, panel_only)?;
        Ok((state, stats))
    }

    fn save_failure(&self, frame: &Bgr, key: &str) {
        let dir = project_root().join("failures");
        let _ = std::fs::create_dir_all(&dir);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = dir.join(format!("{key}_{nanos}.png"));
        if save_png(frame, &path).is_ok() {
            crate::logln!("识别失败截图已保存 {}", path.display());
        }
    }

    fn click_pos(&self, pos: (i32, i32)) -> Result<()> {
        with_host(|h| {
            let pixels = h.mark(pos, (15, 10))?;
            h.perform(pos, (15, 10), &pixels)
        })
    }

    pub fn bind_target(&mut self, coords: &str) -> Result<()> {
        if self.vision.target.is_none() {
            return Ok(());
        }
        if self.vision.pin.is_none() {
            std::fs::create_dir_all(&self.vision.learned)?;
            let path = self.vision.learned.join("coords.txt");
            std::fs::write(&path, coords)?;
            self.vision.pin = Some(coords.to_string());
            crate::logln!("已绑定 {} {coords}", self.vision.target.clone().unwrap_or_default());
        }
        if self.vision.pin.as_deref() != Some(coords) {
            bail!("目标坐标变化，停止");
        }
        Ok(())
    }

    pub fn manual_target(&mut self) -> Result<()> {
        crate::logln!("60 秒内请在游戏中单击目标基地，停在进攻菜单。脚本将核对名称和坐标后继续。");
        let deadline = Instant::now() + Duration::from_secs(60);
        let stop = Arc::new(Mutex::new(false));
        let clicks = Arc::new(Mutex::new(Vec::<(Instant, Bgr, (i32, i32))>::new()));
        let latest = Arc::new(Mutex::new((Instant::now(), self.capture()?)));
        let stop_t = stop.clone();
        let clicks_t = clicks.clone();
        let latest_t = latest.clone();
        let watcher = std::thread::spawn(move || {
            let mut down = false;
            while !*stop_t.lock().unwrap() {
                let pressed = with_host(|h| unsafe {
                    windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) as u16 & 0x8000 != 0
                        && windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == h.hwnd
                });
                if pressed && !down {
                    if let Ok(pos) = with_host(|h| h.locate()) {
                        let latest = latest_t.lock().unwrap().clone();
                        clicks_t.lock().unwrap().push((Instant::now(), latest.1, pos));
                    } else {
                        clicks_t.lock().unwrap().clear();
                    }
                }
                down = pressed;
                std::thread::sleep(Duration::from_millis(12));
            }
        });
        let mut last_frame = self.capture()?;
        let mut last_stats = Stats::default();
        while Instant::now() < deadline {
            with_host(|h| h.wait(0.18))?;
            let stamp = Instant::now();
            let frame = self.capture()?;
            last_frame = frame.clone();
            *latest.lock().unwrap() = (stamp, frame.clone());
            let previous = clicks.lock().unwrap().last().cloned();
            last_stats = Stats::default();
            let state = self.vision.inspect(&frame, &mut last_stats, false)?;
            if state.has("attack") {
                if let Some(coords) = &state.coords {
                    self.bind_target(coords)?;
                }
                crate::logln!(
                    "已确认目标 {} {}",
                    self.vision.target.clone().unwrap_or_default(),
                    self.vision.pin.clone().unwrap_or_else(|| "(48764, 56605)".into())
                );
                if let Some((when, prior, pos)) = previous {
                    if when <= stamp && stamp.duration_since(when) < Duration::from_secs(5) {
                        self.vision.learn(&prior, pos);
                    }
                }
                *stop.lock().unwrap() = true;
                let _ = watcher.join();
                return Ok(());
            }
        }
        *stop.lock().unwrap() = true;
        let _ = watcher.join();
        self.save_failure(&last_frame, "manual");
        bail!("超时，未确认目标，未点击进攻。最后匹配分数 {:?}", last_stats.scores);
    }

    pub fn ensure_selected(&self) -> Result<()> {
        let mut previous_selected = false;
        let mut previous_pos = None;
        let mut clicked = false;
        for _ in 0..12 {
            let (state, stats) = self.screen(false)?;
            if state.has("selected") {
                if previous_selected {
                    return Ok(());
                }
                previous_selected = true;
            } else {
                previous_selected = false;
                if let Some(pos) = state.get("select") {
                    if previous_pos == Some(pos) && !clicked {
                        crate::logln!("点击全选 {:?}", pos);
                        self.click_pos(pos)?;
                        clicked = true;
                        with_host(|h| h.wait(0.6))?;
                    }
                    previous_pos = Some(pos);
                } else {
                    previous_pos = None;
                }
            }
            with_host(|h| h.wait(0.25))?;
            let _ = stats;
        }
        bail!("未确认全选，停止。请保留当前界面截图。");
    }

    pub fn open_formation(&self, timeout: u64) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(timeout);
        let mut previous = None;
        let mut report = Instant::now();
        let mut stats = Stats::default();
        while Instant::now() < deadline {
            let (state, current) = self.screen(true)?;
            stats = current;
            if state.has("close") {
                return Ok(());
            }
            if let Some(pos) = state.get("open") {
                if previous == Some(pos) {
                    crate::logln!("点击 open {:?}", pos);
                    self.click_pos(pos)?;
                    for _ in 0..20 {
                        with_host(|h| h.wait(0.4))?;
                        if self.screen(true)?.0.has("close") {
                            return Ok(());
                        }
                    }
                    bail!("已点击编制，但未确认海军面板。为避免重复点击，已停止");
                }
                previous = Some(pos);
            } else {
                previous = None;
                if Instant::now() >= report {
                    crate::logln!("等待编制按钮恢复，可手动打开海军编制面板 {:?}", stats.scores);
                    report = Instant::now() + Duration::from_secs(15);
                }
            }
            with_host(|h| h.wait(if state.has("open") { 0.3 } else { 1.0 }))?;
        }
        bail!("等待编制超时，未点击。最后匹配分数 {:?}", stats.scores);
    }

    pub fn click(&mut self, key: &str) -> Result<bool> {
        if key == "open" {
            self.open_formation(180)?;
            return Ok(true);
        }
        let attempts = if key == "base" || key == "attack" { 6 } else { 1 };
        let mut state = crate::vision::State::default();
        let mut stats = Stats::default();
        let mut frame = self.capture()?;
        for attempt in 0..attempts {
            if attempt > 0 {
                with_host(|h| h.wait(0.35))?;
            }
            stats = Stats::default();
            if key == "base" || key == "attack" {
                frame = self.capture()?;
                state = self.vision.inspect(&frame, &mut stats, false)?;
            } else {
                let screen = self.screen(key.starts_with("train") || key == "close")?;
                state = screen.0;
                stats = screen.1;
            }
            if key == "base" && state.has("attack") {
                return Ok(true);
            }
            if (key == "train0" || key == "train1") && (!state.has(key) || state.has(&format!("full{}", &key[5..]))) {
                return Ok(false);
            }
            if let Some(p) = state.get(key) {
                if key != "base" || (state.has("selected") && state.has("level34")) {
                    let mut p = p;
                    if key == "base" {
                        p.1 -= 85;
                        if p.1 < 100 {
                            bail!("基地太靠近窗口顶部");
                        }
                    }
                    crate::logln!("点击 {key} {:?}", p);
                    if key == "attack" && self.vision.target.is_some() {
                        let confirm = self.screen(false)?.0;
                        if confirm.get("attack") != Some(p) || confirm.coords != state.coords {
                            bail!("两次目标核验不一致，停止");
                        }
                        if let Some(coords) = confirm.coords.clone() {
                            self.bind_target(&coords)?;
                        }
                    }
                    self.click_pos(p)?;
                    if key == "train0" || key == "train1" {
                        return Ok(true);
                    }
                    with_host(|h| h.wait(1.4))?;
                    if key == "base" {
                        for _ in 0..8 {
                            let confirm = self.screen(false)?.0;
                            if confirm.has("attack") || confirm.coords.is_some() {
                                return Ok(true);
                            }
                            with_host(|h| h.wait(0.35))?;
                        }
                        let failed = self.capture()?;
                        self.save_failure(&failed, "base_menu");
                        bail!("点击后未打开目标进攻菜单，已停止");
                    }
                    return Ok(true);
                }
            }
        }
        crate::logln!("识别结果 {:?} 匹配分数 {:?}", state.points, stats.scores);
        if key == "base" || key == "attack" {
            self.save_failure(&frame, key);
        }
        if key == "base" {
            if !state.has("selected") {
                bail!("没有确认黄色全选标志，已停止");
            }
            if state.has("base") {
                crate::logln!("未确认目标名称下方的 34 级标志，已跳过自动点击");
            }
            self.manual_target()?;
            return Ok(true);
        }
        if key == "attack" {
            bail!("未同时确认全选、目标坐标、名称和进攻按钮，已停止");
        }
        bail!("界面不符，停止 {key}");
    }

    pub fn train_until_full(&mut self, timeout: u64, wait_empty: bool, after_attack: bool) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(timeout);
        let mut next_click = [Instant::now(), Instant::now()];
        let mut stable = 0;
        let mut empty_frames = 0;
        let mut released = !wait_empty;
        let mut trained = false;
        while Instant::now() < deadline {
            let (state, _) = self.screen(true)?;
            if !state.has("close") {
                bail!("海军面板不可见，请检查是否出现提示框");
            }
            stable = if full(&state) && (!after_attack || trained) { stable + 1 } else { 0 };
            if stable >= 2 {
                return Ok(());
            }
            if !released {
                empty_frames = if (0..2).all(|i| state.has(&format!("empty{i}"))) { empty_frames + 1 } else { 0 };
                if empty_frames < 2 {
                    with_host(|h| h.wait(0.5))?;
                    continue;
                }
                released = true;
                crate::logln!("两队均为 0/102，开始本轮补兵");
            }
            let mut order = [0usize, 1];
            order.sort_by_key(|i| next_click[*i]);
            for i in order {
                let key = format!("train{i}");
                if !state.has(&key) || state.has(&format!("full{i}")) {
                    continue;
                }
                if Instant::now() < next_click[i] {
                    continue;
                }
                if let Some(budget) = &self.budget {
                    if budget.remaining < 102 {
                        self.click("close")?;
                        if let Some(budget) = &mut self.budget {
                            budget.refresh()?;
                        }
                        self.click("open")?;
                        break;
                    }
                }
                if self.click(&key)? {
                    if let Some(budget) = &mut self.budget {
                        budget.remaining -= 102;
                    }
                    trained = true;
                    next_click[i] = Instant::now() + Duration::from_secs(2);
                }
                break;
            }
            let now = Instant::now();
            let wait = next_click
                .iter()
                .filter(|t| **t > now)
                .map(|t| t.duration_since(now).as_secs_f64())
                .fold(0.5, f64::min);
            with_host(|h| h.wait(wait))?;
        }
        bail!("等待两队满兵超时，未继续进攻");
    }

    pub fn cycle(&mut self, rounds: Option<u32>, wait_empty: bool, manual: bool) -> Result<()> {
        crate::logln!(
            "{}",
            if wait_empty { "补兵方式：两队清零后训练" } else { "补兵方式：哪队出现训练按钮就补哪队" }
        );
        let mut n = 1u32;
        loop {
            crate::logln!("第 {n} 轮，检查训练和兵力");
            if self.budget.is_some() {
                if self.screen(false)?.0.has("close") {
                    self.click("close")?;
                }
                if let Some(budget) = &mut self.budget {
                    budget.refresh()?;
                }
            }
            if self.budget.is_some() || !self.screen(false)?.0.has("close") {
                self.click("open")?;
            }
            self.train_until_full(1800, wait_empty, n > 1)?;
            self.click("close")?;
            if let Some(budget) = &mut self.budget {
                budget.refresh()?;
            }
            self.ensure_selected()?;
            if manual {
                self.manual_target()?;
            } else {
                self.click("base")?;
            }
            self.click("attack")?;
            crate::logln!("第 {n} 轮已点击进攻");
            if rounds.is_some_and(|limit| n >= limit) {
                return Ok(());
            }
            crate::logln!("等待战损和训练按钮恢复，按住 F10 停止");
            n += 1;
        }
    }

    pub fn background_probe(&mut self) -> Result<()> {
        with_host(|h| {
            if h.background.is_none() {
                bail!("后台测试需要 --background");
            }
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } == h.hwnd {
                bail!("请让终端保持前台，游戏在后台且不要最小化");
            }
            Ok(())
        })?;
        let before = self.capture()?;
        let state = self.vision.inspect(&before, &mut Stats::default(), false)?;
        if !state.has("open") || !(state.has("select") || state.has("selected")) {
            bail!("未确认海军地图，未点击。识别结果 {:?}", state.points);
        }
        crate::logln!("已确认海军地图，测试编制开关");
        let pos = state.get("open").unwrap();
        crate::logln!("向游戏窗口发送一次编制点击 {:?}", pos);
        self.click_pos(pos)?;
        let mut peak: f32 = 0.0;
        let mut after;
        let mut view;
        for i in 0..20 {
            with_host(|h| h.wait(0.4))?;
            after = self.capture()?;
            let mut stats = Stats::default();
            view = self.vision.inspect(&after, &mut stats, true)?;
            let mid = before.width / 2;
            let mut changed = 0usize;
            let mut total = 0usize;
            for y in 0..before.height.min(after.height) {
                for x in mid..before.width.min(after.width) {
                    let a = before.pixel(x, y);
                    let b = after.pixel(x, y);
                    let delta = a[0].abs_diff(b[0]).max(a[1].abs_diff(b[1])).max(a[2].abs_diff(b[2]));
                    if delta > 45 {
                        changed += 1;
                    }
                    total += 1;
                }
            }
            let ratio = changed as f32 / total.max(1) as f32;
            peak = peak.max(ratio);
            if i == 0 || i == 4 || i == 19 || view.has("close") {
                crate::logln!("右半屏变化 {:.1}%，编制入口 {:?}", ratio * 100.0, view.get("open"));
            }
            if view.has("close") {
                break;
            }
            if i == 19 {
                self.save_failure(&before, "probe_before");
                self.save_failure(&after, "probe_after");
                if view.has("open") && peak < 0.15 {
                    bail!("编制入口仍在，未观察到面板打开。游戏可能忽略了后台鼠标消息");
                }
                bail!("画面有变化但未确认海军面板，请查看失败截图，已停止点击");
            }
        }
        crate::logln!("已识别海军编制，正在关闭");
        self.click("close")?;
        if !self.screen(false)?.0.has("open") {
            bail!("未确认地图恢复，后台点击测试未通过");
        }
        with_host(|h| {
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } == h.hwnd {
                bail!("客户端切到了前台，无法确认纯后台操作");
            }
            Ok(())
        })?;
        crate::logln!("后台测试通过，编制面板已打开并关闭，未训练或进攻");
        Ok(())
    }
}
