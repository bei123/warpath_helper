use anyhow::{Result, bail};
use std::time::{Duration, Instant};

/// Only for read-only steps. Never retry an entire action or round.
#[derive(Default)]
pub(crate) struct Recovery {
    since: Option<Instant>,
    failures: u32,
}

impl Recovery {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn delay(&mut self, now: Instant) -> Option<Duration> {
        let elapsed = now.duration_since(*self.since.get_or_insert(now));
        if elapsed >= Duration::from_secs(10) || self.failures >= 12 {
            return None;
        }
        let delay = Duration::from_millis(100 << self.failures.min(3));
        self.failures += 1;
        Some(delay)
    }

    pub fn pause(
        &mut self,
        stage: &str,
        err: anyhow::Error,
        stop: impl Fn() -> bool,
    ) -> Result<()> {
        let Some(delay) = self.delay(Instant::now()) else {
            return Err(err.context(format!("{stage}恢复超时，已停止")));
        };
        crate::logln!(
            "{stage}失败：{err}，{} ms 后重试（{}）",
            delay.as_millis(),
            self.failures
        );
        for _ in 0..delay.as_millis() / 20 {
            if stop() || crate::control::stop_requested() {
                bail!("已停止");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if stop() || crate::control::stop_requested() {
            bail!("已停止");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_backoff_and_reset() {
        let mut r = Recovery::default();
        let now = Instant::now();
        for ms in [100, 200, 400, 800, 800] {
            assert_eq!(r.delay(now), Some(Duration::from_millis(ms)));
        }
        assert_eq!(r.delay(now + Duration::from_secs(10)), None);
        r.reset();
        for i in 0..12 {
            assert!(r.delay(now).is_some(), "{i}");
        }
        assert_eq!(r.delay(now), None);
    }
    #[test]
    fn cancel_during_recovery() {
        let err = Recovery::default()
            .pause("测试", anyhow::anyhow!("offline"), || true)
            .unwrap_err();
        assert_eq!(err.to_string(), "已停止");
    }
}
