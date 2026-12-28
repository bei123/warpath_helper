use super::*;

pub(super) fn click_hit(host: &Host, frame: &Bgr, hit: &QuizHit, round_start: Instant) -> Result<bool> {
    let Some(choice) = hit.choice.as_deref() else {
        if !hit.answer.is_empty() {
            crate::logln!("已匹配答案，但没有对应到选项，未点击");
        }
        return Ok(false);
    };
    let index = match choice {
        "A" => 0,
        "B" => 1,
        "C" => 2,
        "D" => 3,
        _ => return Ok(false),
    };
    let Some(&(x, y)) = hit.clicks.get(index) else {
        crate::logln!("没有找到选项 {choice} 的点击位置");
        return Ok(false);
    };
    let live = host.geometry()?;
    let bounds_w = live[2].max(1);
    let bounds_h = live[3].max(1);
    let click_x = x * bounds_w / frame.width.max(1) as i32;
    let click_y = y * bounds_h / frame.height.max(1) as i32;
    let selected_now = |shot: &Bgr| {
        let check_x = x * shot.width.max(1) as i32 / frame.width.max(1) as i32;
        let check_y = y * shot.height.max(1) as i32 / frame.height.max(1) as i32;
        option_selected(shot, check_x, check_y)
    };
    if selected_now(frame) {
        crate::logln!("已点击选项 {choice}");
        return Ok(true);
    }
    host::activate_window(host.hwnd)?;
    for attempt in 1..=3 {
        if attempt > 1 {
            if let Ok(before) = host.capture_latest() {
                if selected_now(&before) {
                    crate::logln!("已点击选项 {choice}");
                    return Ok(true);
                }
            }
        }
        if attempt == 1 {
            host.click_client_fast(click_x, click_y)?;
        } else {
            host.click_client(click_x, click_y)?;
        }
        crate::logln!("点击已发出：{choice}，首帧至松键 {} ms，第 {attempt} 次", round_start.elapsed().as_millis());
        if wait_option_selected(host, &selected_now) {
            crate::logln!("已点击选项 {choice}");
            return Ok(true);
        }
        crate::logln!("选项 {choice} 尚未选中，重试 {attempt}");
    }
    Ok(false)
}

fn wait_option_selected(host: &Host, selected_now: &impl Fn(&Bgr) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_millis(320);
    loop {
        let remain = deadline.saturating_duration_since(Instant::now());
        if remain.is_zero() {
            return false;
        }
        let slice = remain.min(Duration::from_millis(40)).as_millis().max(1) as u64;
        if let Ok(after) = host.capture_timeout(slice) {
            if selected_now(&after) {
                return true;
            }
        }
    }
}

pub fn option_selected(frame: &Bgr, x: i32, y: i32) -> bool {
    let max_dy = (frame.height as i32 * 5 / 100).clamp(18, 56);
    let min_run = (frame.width * 10 / 100).max(48);
    gold_run_near(frame, x, y, -1, max_dy, min_run) || gold_run_near(frame, x, y, 1, max_dy, min_run)
}

fn gold_run_near(frame: &Bgr, x: i32, y: i32, dir: i32, max_dy: i32, min_run: usize) -> bool {
    for dy in 0..=max_dy {
        let yy = y + dir * dy;
        if yy < 0 || yy >= frame.height as i32 {
            break;
        }
        if gold_run_through(frame, x, yy as usize, min_run) {
            return true;
        }
    }
    false
}

fn gold_run_through(frame: &Bgr, x: i32, y: usize, min_run: usize) -> bool {
    if y >= frame.height || frame.width == 0 {
        return false;
    }
    let mut run = 0usize;
    let mut best = 0usize;
    let mut best_x0 = 0usize;
    let mut best_x1 = 0usize;
    let mut run_x0 = 0usize;
    let mut gap = 0usize;
    for xx in 0..frame.width {
        if gold_border(frame.pixel(xx, y)) {
            if run == 0 {
                run_x0 = xx;
            }
            run += 1;
            gap = 0;
        } else if run > 0 && gap < 2 {
            gap += 1;
            run += 1;
        } else {
            if run > best {
                best = run;
                best_x0 = run_x0;
                best_x1 = xx.saturating_sub(gap + 1);
            }
            run = 0;
            gap = 0;
        }
    }
    if run > best {
        best = run;
        best_x0 = run_x0;
        best_x1 = frame.width.saturating_sub(1);
    }
    if best < min_run {
        return false;
    }
    let click_x = x.clamp(0, frame.width.saturating_sub(1) as i32) as usize;
    click_x + 12 >= best_x0 && click_x <= best_x1 + 12
}

fn gold_border(pixel: [u8; 3]) -> bool {
    let [b, g, r] = pixel;
    let r = r as i16;
    let g = g as i16;
    let b = b as i16;
    r > 160 && g > 120 && r > b + 30 && g > b + 10
}
