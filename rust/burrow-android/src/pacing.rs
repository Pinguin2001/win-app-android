//! Frame pacing logic of the Android presenter that needs no NDK, so it is unit-tested on
//! desktop Linux: per-layer frame-rate votes from content cadence (SPEC §6.6 `setFrameRate`)
//! and the per-frame numbers the compositor thread logs (copy time, work time, present
//! latency, late and skipped frames), from which the presenter-thread decision is made.
//!
//! All times are `CLOCK_MONOTONIC` nanoseconds.

use std::collections::VecDeque;

/// Updates looked at to estimate a layer's rate.
const CADENCE_WINDOW_NS: u64 = 500_000_000;
/// Fewer updates than this in the window: too slow or too sparse to vote for.
const CADENCE_MIN_UPDATES: usize = 6;
/// A new vote must be seen this many updates in a row before it is sent (no flapping).
const CADENCE_STABLE: u32 = 8;
/// A layer with no update for this long loses its vote.
pub const CADENCE_IDLE_NS: u64 = 1_000_000_000;

/// One layer's content rate, turned into a frame-rate vote of 60, 90 or 120 Hz, or 0 (no
/// preference: slow or irregular content is left to the platform's own heuristics).
#[derive(Debug, Default)]
pub struct Cadence {
    times: VecDeque<u64>,
    /// The vote last sent.
    vote: f32,
    candidate: f32,
    seen: u32,
    /// Reused for the intervals (no allocation per frame).
    scratch: Vec<u64>,
}

impl Cadence {
    /// New content at `now`. Returns a new vote to send, if it changed.
    pub fn update(&mut self, now: u64, cap: Option<f32>) -> Option<f32> {
        self.times.push_back(now);
        while let Some(&t) = self.times.front()
            && now.saturating_sub(t) > CADENCE_WINDOW_NS
        {
            self.times.pop_front();
        }
        let rate = self.rate();
        let mut want = bucket(rate);
        if let Some(cap) = cap
            && want > cap
        {
            want = cap;
        }
        if want == self.vote {
            self.seen = 0;
            return None;
        }
        if want == self.candidate {
            self.seen += 1;
        } else {
            self.candidate = want;
            self.seen = 1;
        }
        if self.seen >= CADENCE_STABLE {
            self.vote = want;
            self.seen = 0;
            return Some(want);
        }
        None
    }

    /// No update since `now - CADENCE_IDLE_NS`: returns `Some(0.0)` once, to drop the vote.
    pub fn idle(&mut self, now: u64) -> Option<f32> {
        let last = *self.times.back()?;
        if self.vote != 0.0 && now.saturating_sub(last) > CADENCE_IDLE_NS {
            self.vote = 0.0;
            self.candidate = 0.0;
            self.seen = 0;
            self.times.clear();
            return Some(0.0);
        }
        None
    }

    /// The vote last sent.
    pub fn vote(&self) -> f32 {
        self.vote
    }

    /// Forgets the sent vote (a new surface control has none), so the next update resends.
    pub fn reset_vote(&mut self) {
        self.vote = 0.0;
        self.candidate = 0.0;
        self.seen = 0;
    }

    /// Updates per second from the median interval: robust to a hitch, and it moves from one
    /// cadence to the next without passing through the rates in between.
    fn rate(&mut self) -> f64 {
        if self.times.len() < CADENCE_MIN_UPDATES {
            return 0.0;
        }
        let intervals = &mut self.scratch;
        intervals.clear();
        intervals.extend(
            self.times
                .iter()
                .zip(self.times.iter().skip(1))
                .map(|(a, b)| b - a),
        );
        let mid = intervals.len() / 2;
        let median = *intervals.select_nth_unstable(mid).1;
        if median == 0 {
            return 0.0;
        }
        1e9 / median as f64
    }
}

fn bucket(rate: f64) -> f32 {
    if rate > 100.0 {
        120.0
    } else if rate > 75.0 {
        90.0
    } else if rate > 45.0 {
        60.0
    } else {
        0.0
    }
}

/// Thermal headroom at or above this caps every vote at 60 Hz (SPEC §6.6); below
/// `THERMAL_RELEASE` the cap is lifted again.
pub const THERMAL_CAP: f32 = 0.9;
pub const THERMAL_RELEASE: f32 = 0.75;

/// The frame-rate cap for a thermal headroom reading, with hysteresis around the current cap.
pub fn thermal_cap(headroom: Option<f32>, current: Option<f32>) -> Option<f32> {
    match headroom {
        Some(h) if h >= THERMAL_CAP => Some(60.0),
        Some(h) if h < THERMAL_RELEASE => None,
        _ => current,
    }
}

/// How often the stats are logged.
pub const REPORT_PERIOD_NS: u64 = 5_000_000_000;

/// Per-frame numbers of the compositor thread, logged every [`REPORT_PERIOD_NS`].
#[derive(Debug, Default)]
pub struct FrameStats {
    since: u64,
    frames: u32,
    /// Vsync to `apply`: input, render (copies included) and the transaction, µs.
    work_us: Vec<u32>,
    /// AHB writes per frame, µs: release-fence wait, lock, the copy itself, unlock.
    fence_us: Vec<u32>,
    lock_us: Vec<u32>,
    copy_us: Vec<u32>,
    unlock_us: Vec<u32>,
    copied_px: u64,
    /// Work start to present-fence signal, µs (frames with a real present time only).
    latency_us: Vec<u32>,
    /// Frames presented later than their expected vsync (by more than half a refresh).
    late: u32,
    /// Frames presented with the estimated time (no present fence).
    estimated: u32,
    /// Vsyncs skipped because too many transactions were in flight.
    skipped: u32,
}

impl FrameStats {
    /// One submitted frame: its work time, its AHB write times `[fence, lock, copy, unlock]`
    /// and the pixels copied.
    pub fn frame(&mut self, work_ns: u64, write_ns: [u64; 4], copied_px: u64) {
        self.frames += 1;
        self.work_us.push((work_ns / 1000) as u32);
        let [fence, lock, copy, unlock] = write_ns.map(|ns| (ns / 1000) as u32);
        self.fence_us.push(fence);
        self.lock_us.push(lock);
        self.copy_us.push(copy);
        self.unlock_us.push(unlock);
        self.copied_px += copied_px;
    }

    pub fn skipped(&mut self) {
        self.skipped += 1;
    }

    /// A frame reached the screen. `latency_ns` is `None` when only the estimate is known.
    pub fn presented(&mut self, latency_ns: Option<u64>, late: bool) {
        match latency_ns {
            Some(ns) => self.latency_us.push((ns / 1000) as u32),
            None => self.estimated += 1,
        }
        if late {
            self.late += 1;
        }
    }

    /// The log line for the period that ended at `now`, if one is due and anything happened;
    /// starts a new period.
    pub fn report(&mut self, now: u64) -> Option<String> {
        if self.since == 0 {
            self.since = now;
            return None;
        }
        let span = now.saturating_sub(self.since);
        if span < REPORT_PERIOD_NS {
            return None;
        }
        let line = (self.frames > 0 || self.skipped > 0).then(|| {
            let secs = span as f64 / 1e9;
            format!(
                "frames {} ({:.1}/s), work p50 {} p95 {} µs, write p50/p95 µs: fence {}/{} \
                 lock {}/{} copy {}/{} unlock {}/{} ({:.1} MPx/s), \
                 present latency p50 {} p95 {} µs, late {}, no fence {}, skipped {}",
                self.frames,
                self.frames as f64 / secs,
                percentile(&mut self.work_us, 50),
                percentile(&mut self.work_us, 95),
                percentile(&mut self.fence_us, 50),
                percentile(&mut self.fence_us, 95),
                percentile(&mut self.lock_us, 50),
                percentile(&mut self.lock_us, 95),
                percentile(&mut self.copy_us, 50),
                percentile(&mut self.copy_us, 95),
                percentile(&mut self.unlock_us, 50),
                percentile(&mut self.unlock_us, 95),
                self.copied_px as f64 / 1e6 / secs,
                percentile(&mut self.latency_us, 50),
                percentile(&mut self.latency_us, 95),
                self.late,
                self.estimated,
                self.skipped,
            )
        });
        *self = Self {
            since: now,
            ..Self::default()
        };
        line
    }
}

/// The `p`th percentile (nearest rank); 0 for no samples.
fn percentile(samples: &mut [u32], p: usize) -> u32 {
    if samples.is_empty() {
        return 0;
    }
    samples.sort_unstable();
    let rank = (p * samples.len()).div_ceil(100).max(1);
    samples[rank - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn feed(c: &mut Cadence, start: u64, interval: u64, n: u64, cap: Option<f32>) -> Vec<f32> {
        (0..n)
            .filter_map(|i| c.update(start + i * interval, cap))
            .collect()
    }

    #[test]
    fn steady_cadences_vote_their_bucket_once() {
        let mut c = Cadence::default();
        assert_eq!(feed(&mut c, MS, 8_333_333, 100, None), vec![120.0]);
        let mut c = Cadence::default();
        assert_eq!(feed(&mut c, MS, 11_111_111, 100, None), vec![90.0]);
        let mut c = Cadence::default();
        assert_eq!(feed(&mut c, MS, 16_666_667, 100, None), vec![60.0]);
        // 30 fps video: no vote, the platform decides.
        let mut c = Cadence::default();
        assert!(feed(&mut c, MS, 33_333_333, 100, None).is_empty());
        assert_eq!(c.vote(), 0.0);
    }

    #[test]
    fn a_change_must_hold_before_the_vote_moves() {
        let mut c = Cadence::default();
        feed(&mut c, MS, 8_333_333, 100, None);
        assert_eq!(c.vote(), 120.0);
        // A few slow frames (a hitch) do not move the vote.
        let t = MS + 100 * 8_333_333;
        assert!(feed(&mut c, t, 30 * MS, 3, None).is_empty());
        assert_eq!(c.vote(), 120.0);
        // Content that really drops to 60 does.
        let t = t + 3 * 30 * MS;
        assert_eq!(feed(&mut c, t, 16_666_667, 100, None), vec![60.0]);
    }

    #[test]
    fn idle_layers_drop_their_vote_and_thermal_caps_it() {
        let mut c = Cadence::default();
        feed(&mut c, MS, 8_333_333, 100, None);
        let last = MS + 99 * 8_333_333;
        assert_eq!(c.idle(last + 500 * MS), None);
        assert_eq!(c.idle(last + 1_100 * MS), Some(0.0));
        assert_eq!(c.idle(last + 2_000 * MS), None, "dropped once");

        let mut c = Cadence::default();
        assert_eq!(
            feed(&mut c, MS, 8_333_333, 100, Some(60.0)),
            vec![60.0],
            "120 Hz content votes 60 under the thermal cap"
        );
        assert_eq!(thermal_cap(Some(0.95), None), Some(60.0));
        assert_eq!(thermal_cap(Some(0.8), Some(60.0)), Some(60.0), "hysteresis");
        assert_eq!(thermal_cap(Some(0.5), Some(60.0)), None);
        assert_eq!(
            thermal_cap(None, Some(60.0)),
            Some(60.0),
            "unknown keeps the cap"
        );
    }

    #[test]
    fn stats_report_percentiles_once_per_period() {
        let mut s = FrameStats::default();
        assert_eq!(s.report(1), None, "the first call starts the period");
        for i in 1..=100u64 {
            s.frame(i * 1000, [0, i * 300, i * 100, i * 200], 1000);
            s.presented(Some(i * 10_000), i > 98);
        }
        s.presented(None, false);
        s.skipped();
        assert_eq!(s.report(1 + REPORT_PERIOD_NS / 2), None, "not due yet");
        let line = s.report(1 + REPORT_PERIOD_NS).unwrap();
        assert!(line.contains("frames 100 (20.0/s)"), "{line}");
        assert!(line.contains("work p50 50 p95 95 µs"), "{line}");
        assert!(
            line.contains("fence 0/0 lock 15/28 copy 5/9 unlock 10/19"),
            "{line}"
        );
        assert!(
            line.contains("present latency p50 500 p95 950 µs"),
            "{line}"
        );
        assert!(line.contains("late 2, no fence 1, skipped 1"), "{line}");
        assert_eq!(
            s.report(1 + 2 * REPORT_PERIOD_NS),
            None,
            "idle period: nothing"
        );
    }
}
