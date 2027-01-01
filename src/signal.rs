//! Measurements from one reference. RSSI is not a distance or an identity proof.
use crate::{preferences::Example, rules::Rules};
use std::{collections::VecDeque, time::Duration};

pub const FRESH: Duration = Duration::from_secs(3);
const WINDOW: usize = 5;
pub const SAMPLES: usize = 7;
/// Bluetooth reports this value when a packet arrived without a measurement.
pub const RSSI_UNAVAILABLE: i16 = 127;
const FIRST_SAMPLE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reference {
    Example(Example),
    /// An ephemeral native reference scoped to the source that created it.
    Native(u64),
}

#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub device: Reference,
    pub at: Duration,
    pub dbm: i16,
}

impl Reading {
    pub fn valid(self, device: Reference, now: Duration) -> bool {
        self.device == device
            && (-127..=20).contains(&self.dbm)
            && self.at <= now
            && now - self.at < FRESH
    }
}

#[derive(Debug, Default)]
pub(crate) struct Filter {
    readings: VecDeque<Reading>,
    latest: Option<Duration>,
}

impl Filter {
    pub fn push(&mut self, reading: Reading, device: Reference, now: Duration) -> bool {
        if !reading.valid(device, now) || self.latest.is_some_and(|last| reading.at <= last) {
            return false;
        }
        if self.readings.len() == WINDOW {
            self.readings.pop_front();
        }
        self.latest = Some(reading.at);
        self.readings.push_back(reading);
        true
    }

    pub fn last(&self) -> Option<Reading> {
        self.readings.back().copied()
    }

    pub fn reset(&mut self, now: Duration) {
        self.readings.clear();
        // Reject queued samples from before this boundary, even when still fresh.
        self.latest = self.latest.max(now.checked_sub(Duration::from_nanos(1)));
    }

    /// Return the timestamp of the last observation if the whole window went stale.
    pub fn expire(&mut self, now: Duration) -> Option<Duration> {
        let last = self.last()?;
        self.readings
            .retain(|entry| now.saturating_sub(entry.at) < FRESH);
        self.readings.is_empty().then_some(last.at)
    }

    pub fn median(&self) -> Option<i16> {
        let n = self.readings.len();
        if n == 0 {
            return None;
        }
        let mut values = [0; WINDOW];
        for (dest, sample) in values.iter_mut().zip(&self.readings) {
            *dest = sample.dbm;
        }
        values[..n].sort_unstable();
        Some((values[(n - 1) / 2] + values[n / 2]) / 2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Desk,
    Away,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    pub near: i16,
    pub far: i16,
}

pub const WALK_SECONDS: u64 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Desk,
    Walk(u64),
    Away,
    Return,
    Done,
    Retry,
}

impl Step {
    pub fn running(self) -> bool {
        matches!(self, Self::Desk | Self::Walk(_) | Self::Away | Self::Return)
    }
}

/// Calibration is deliberately ephemeral. A change of device creates a new measurement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calibration {
    desk: Vec<i16>,
    away: Vec<i16>,
    capture: Option<Position>,
    step: Option<Step>,
    interrupted: bool,
    last: Duration,
}

impl Calibration {
    pub fn start(&mut self, position: Position, now: Duration) {
        if position == Position::Desk {
            self.desk.clear();
        } else if self.desk.len() != SAMPLES {
            return;
        }
        self.away.clear();
        self.step = None;
        self.capture = Some(position);
        self.interrupted = false;
        self.last = now;
    }

    pub fn start_guide(&mut self, now: Duration) {
        self.start(Position::Desk, now);
        self.step = Some(Step::Desk);
    }

    pub fn step(&self) -> Option<Step> {
        self.step
    }

    pub fn confirm_return(&mut self) {
        if self.step == Some(Step::Return) {
            self.step = Some(Step::Done);
        }
    }

    pub fn central_range(&self, position: Position) -> Option<(i16, i16)> {
        let values = match position {
            Position::Desk => &self.desk,
            Position::Away => &self.away,
        };
        (values.len() == SAMPLES).then(|| (values[1], values[SAMPLES - 2]))
    }

    pub fn progress(&self) -> (usize, usize) {
        (self.desk.len(), self.away.len())
    }

    pub fn capturing(&self) -> Option<Position> {
        self.capture
    }

    pub fn interrupted(&self) -> bool {
        self.interrupted
    }

    pub fn interrupt(&mut self) {
        if self.step.is_some_and(Step::running) {
            self.step = None;
            self.interrupted = true;
        }
        if let Some(position) = self.capture.take() {
            self.values(position).clear();
            self.interrupted = true;
        }
    }

    fn values(&mut self, position: Position) -> &mut Vec<i16> {
        match position {
            Position::Desk => &mut self.desk,
            Position::Away => &mut self.away,
        }
    }

    /// A partial series cannot span a stale signal, a pause or a session change.
    pub fn expire(&mut self, now: Duration) {
        if let Some(Step::Walk(_)) = self.step {
            let Some(elapsed) = now.checked_sub(self.last) else {
                return self.interrupt();
            };
            let remaining = WALK_SECONDS.saturating_sub(elapsed.as_secs());
            if remaining == 0 {
                // Start at this poll, so buffered packets from the walk cannot count.
                self.start(Position::Away, now);
                self.step = Some(Step::Away);
            } else {
                self.step = Some(Step::Walk(remaining));
            }
        }
        let Some(position) = self.capture else { return };
        let timeout = if self.values(position).is_empty() {
            FIRST_SAMPLE_TIMEOUT
        } else {
            FRESH
        };
        if now < self.last || now - self.last >= timeout {
            self.interrupt();
        }
    }

    /// One sample per 300 ms at most. Seven packets in a burst are not a measurement.
    pub fn record(&mut self, sample: Reading, device: Reference, now: Duration) {
        self.expire(now);
        let Some(position) = self.capture else { return };
        if !sample.valid(device, now)
            || sample.at < self.last
            || (!self.values(position).is_empty()
                && sample.at - self.last < Duration::from_millis(300))
        {
            return;
        }
        self.last = sample.at;
        let values = self.values(position);
        values.push(sample.dbm);
        if values.len() == SAMPLES {
            values.sort_unstable();
            self.capture = None;
            self.step = match self.step {
                Some(Step::Desk) => Some(Step::Walk(WALK_SECONDS)),
                Some(Step::Away) if self.thresholds().is_some() => Some(Step::Return),
                Some(Step::Away) => Some(Step::Retry),
                step => step,
            };
        }
    }

    pub fn complete(&self) -> bool {
        self.desk.len() == SAMPLES && self.away.len() == SAMPLES
    }

    pub fn accepts(&self, rules: Rules) -> bool {
        self.thresholds().is_some()
            && rules.valid()
            && rules.near_dbm <= self.desk[1]
            && rules.far_dbm >= self.away[SAMPLES - 2]
    }

    pub fn thresholds(&self) -> Option<Thresholds> {
        if !self.complete() {
            return None;
        }
        // Require a gap even after accounting for the central five readings at each site.
        let high = self.desk[1].min(Rules::MAX_DBM);
        let low = self.away[SAMPLES - 2].max(Rules::MIN_DBM);
        if high - low < Rules::GAP {
            return None;
        }
        let margin = ((high - low) / 4).min((high - low - Rules::GAP) / 2);
        Some(Thresholds {
            near: high - margin,
            far: low + margin,
        })
    }
}

#[cfg(any(windows, target_os = "linux", test))]
pub(crate) fn parse_address(value: &str) -> Option<u64> {
    let bytes = value.as_bytes();
    match bytes.len() {
        12 if bytes.iter().all(u8::is_ascii_hexdigit) => {}
        17 if matches!(bytes[2], b':' | b'-')
            && bytes.iter().enumerate().all(|(i, b)| {
                if i % 3 == 2 {
                    *b == bytes[2]
                } else {
                    b.is_ascii_hexdigit()
                }
            }) => {}
        _ => return None,
    }
    let digits = value.replace([':', '-'], "");
    u64::from_str_radix(&digits, 16)
        .ok()
        .filter(|&n| n != 0 && n != 0xffff_ffff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accept_only_complete_unambiguous_bluetooth_addresses() {
        for value in ["A0:1b:2c:3d:4e:5f", "a0-1B-2c-3d-4e-5f", "A01B2C3D4E5F"] {
            assert_eq!(parse_address(value), Some(0xa01b_2c3d_4e5f));
        }
        for bad in [
            "",
            "000000000000",
            "ff:ff:ff:ff:ff:ff",
            "a0:1b2c3d4e5f",
            "a0:1b-2c:3d:4e:5f",
            "a0:1b:2c:3d:4e:ZZ",
        ] {
            assert_eq!(parse_address(bad), None);
        }
    }

    const ID: Reference = Reference::Native(7);
    fn reading(ms: u64, dbm: i16) -> Reading {
        Reading {
            device: ID,
            at: Duration::from_millis(ms),
            dbm,
        }
    }

    #[test]
    fn median_rejects_stale_duplicate_wrong_future_and_outlier_samples() {
        let mut f = Filter::default();
        let now = Duration::from_secs(5);
        for (at, dbm) in [
            (2100, -52),
            (2500, -48),
            (3000, -101),
            (3500, -50),
            (4000, -49),
        ] {
            assert!(f.push(reading(at, dbm), ID, now));
        }
        assert_eq!(f.median(), Some(-50));
        for r in [
            reading(3900, -10),
            reading(4000, -10),
            reading(5001, -10),
            reading(4500, 127),
        ] {
            assert!(!f.push(r, ID, now));
        }
        assert!(!f.push(reading(4500, -42), Reference::Native(8), now));
        f.expire(Duration::from_millis(6000));
        assert_eq!(f.median(), Some(-49));
        assert_eq!(
            f.expire(Duration::from_millis(7000)),
            Some(Duration::from_secs(4))
        );
        assert_eq!(f.median(), None);
        assert!(!f.push(reading(4000, -45), ID, Duration::from_secs(7)));
    }

    #[test]
    fn calibration_uses_two_series_and_rejects_overlap_or_bursts() {
        let mut c = Calibration::default();
        c.start(Position::Away, Duration::ZERO);
        assert_eq!(c.capturing(), None);
        c.start(Position::Desk, Duration::ZERO);
        for i in 0..7 {
            c.record(reading(i, -50), ID, Duration::from_secs(1));
        }
        assert_eq!(c.progress(), (1, 0));
        for i in 1..7 {
            let sample = reading(i * 500, -50);
            c.record(sample, ID, sample.at);
        }
        for (offset, level, valid) in [(4, -55, false), (10, -80, true)] {
            c.start(Position::Away, Duration::from_secs(offset));
            for i in 0..7 {
                let sample = reading(offset * 1000 + i * 500, level);
                c.record(sample, ID, sample.at);
            }
            assert!(c.complete());
            assert_eq!(c.thresholds().is_some(), valid);
        }
        assert_eq!(
            c.thresholds(),
            Some(Thresholds {
                near: -57,
                far: -73
            })
        );
        c.start(Position::Desk, Duration::from_secs(15));
        assert_eq!(c.thresholds(), None);
    }
}
