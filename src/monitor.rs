//! Live controller. Its inputs cannot express simulated login, time travel or keystrokes.
use crate::{
    clock::Clock,
    policy::{Effect, Event, Phase, Policy},
    rules::Rules,
    session::{Failure, Limitation, Session},
    signal::{Calibration, FRESH, Position, Reading, Reference},
};
use std::{collections::BTreeMap, time::Duration};

/// Keep a device on the list through the pauses of a slow advertiser.
const LISTED: Duration = Duration::from_secs(30);
/// How long a chosen device may take to show a steady signal before the user is told.
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Device {
    /// Unique within one observation only. Never persisted or used for authentication.
    pub id: u64,
    pub name: String,
    /// The computer already knows this device.
    pub paired: bool,
    /// The address changes from time to time, so the device cannot be recognized later.
    pub rotating: bool,
}

impl Device {
    /// A label is untrusted, even when the computer already recognizes this device.
    pub(crate) fn from_label(id: u64, label: &str) -> Self {
        let name: String = label
            .chars()
            .filter(|ch| !ch.is_control() && !matches!(ch,
                '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
            ))
            .take(48)
            .collect();
        let name = match name.trim() {
            "" => "Aparelho BLE",
            text => text,
        };
        Self {
            id,
            name: name.into(),
            ..Self::default()
        }
    }
}

/// Whether the chosen device can be followed. The user decides first and reads this next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Checking,
    Good,
    Rotating,
    /// Heard from time to time, with pauses too long to calibrate or to follow.
    Sparse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Reading,
    Armed,
    Unavailable(Failure),
}

#[derive(Debug, Clone, Copy)]
pub enum Command {
    Select(u64),
    Measure(Position),
    Guide,
    CancelGuide,
    Configure(Rules),
    Arm,
    Disarm,
    Pause(bool),
}

pub use crate::session::Notice;

/// An adapter must check its health even when there are no advertisements.
pub trait Source {
    fn poll(&mut self) -> Result<Vec<Reading>, Failure>;
    /// For platforms that learn opaque device handles from the first advertisement.
    fn take_discoveries(&mut self) -> Vec<Device> {
        Vec::new()
    }
    /// Some devices send their name after the first advertisement.
    fn take_names(&mut self) -> Vec<Device> {
        Vec::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub mode: Mode,
    pub limitation: Option<Limitation>,
    pub devices: Vec<Device>,
    /// Recent signal of each listed device, to find one by moving it.
    pub levels: BTreeMap<u64, i16>,
    pub selected: Option<Device>,
    pub fit: Option<Fit>,
    pub rssi: Option<i16>,
    pub rules: Rules,
    pub phase: Phase,
    pub message: &'static str,
    pub countdown: Option<u64>,
    /// Retain the latest predicted action through the return to the desk.
    pub preview: Option<&'static str>,
    pub predictions: u64,
    pub paused: bool,
    pub ready: bool,
    pub calibration: Calibration,
}

impl Snapshot {
    pub fn new(rules: Rules) -> Self {
        Self {
            mode: Mode::Reading,
            limitation: None,
            devices: Vec::new(),
            levels: BTreeMap::new(),
            selected: None,
            fit: None,
            rssi: None,
            rules,
            phase: Phase::Open,
            message: "Procurando sinais Bluetooth estáveis…",
            countdown: None,
            preview: None,
            predictions: 0,
            paused: false,
            ready: false,
            calibration: Calibration::default(),
        }
    }

    pub(crate) fn same_but_list(&self, other: &Self) -> bool {
        *self
            == Self {
                devices: self.devices.clone(),
                levels: self.levels.clone(),
                ..other.clone()
            }
    }
}

struct Candidate {
    device: Device,
    first: Duration,
    latest: Option<Duration>,
    count: u8,
    heard: u8,
    level: f32,
}

impl Candidate {
    fn new(device: Device) -> Self {
        Self {
            device,
            first: Duration::ZERO,
            latest: None,
            count: 0,
            heard: 0,
            level: 0.,
        }
    }

    fn observe(&mut self, at: Duration, dbm: i16) {
        if self.latest.is_some_and(|last| at <= last) {
            return;
        }
        let dbm = f32::from(dbm);
        if self.latest.is_none_or(|last| at - last >= FRESH) {
            self.first = at;
            self.count = 0;
            self.level = dbm;
        } else {
            // Follow a hand that brings the device closer, without jumping at every packet.
            self.level += (dbm - self.level) * 0.4;
        }
        self.latest = Some(at);
        self.count = self.count.saturating_add(1);
        self.heard = self.heard.saturating_add(1);
    }

    fn listed(&self, now: Duration) -> bool {
        self.heard >= 3
            && self
                .latest
                .is_some_and(|last| now.saturating_sub(last) < LISTED)
    }

    fn stable(&self, now: Duration) -> bool {
        self.count >= 3
            && self.latest.is_some_and(|last| {
                last - self.first >= Duration::from_secs(1) && now.saturating_sub(last) < FRESH
            })
    }
}

pub struct Monitor<C, R, S> {
    clock: C,
    source: R,
    session: S,
    catalog: Vec<Candidate>,
    policy: Option<Policy>,
    status: Snapshot,
    last_tick: Duration,
    /// Row order, strongest first. It holds still long enough to be clicked.
    order: Vec<u64>,
    ordered: Option<Duration>,
    chosen_at: Duration,
}

impl<C: Clock, R: Source, S: Session> Monitor<C, R, S> {
    pub fn new(clock: C, source: R, session: S, paired: Vec<Device>, rules: Rules) -> Self {
        let mut status = Snapshot::new(rules);
        status.limitation = session.limitation();
        let catalog = paired.into_iter().map(Candidate::new).collect();
        Self {
            last_tick: clock.now(),
            clock,
            source,
            session,
            catalog,
            policy: None,
            status,
            order: Vec::new(),
            ordered: None,
            chosen_at: Duration::ZERO,
        }
    }

    pub fn status(&self) -> &Snapshot {
        &self.status
    }

    fn fault(&mut self, failure: Failure) {
        self.status.mode = Mode::Unavailable(failure);
        self.status.message = failure.message();
        self.status.ready = false;
        self.status.phase = Phase::Password;
        self.status.countdown = None;
        self.status.preview = None;
        self.status.rssi = None;
        self.status.devices.clear();
        self.status.levels.clear();
        self.status.fit = None;
        self.status.calibration = Calibration::default();
        self.policy = None;
    }

    fn update(&mut self, now: Duration, event: Event) {
        let Some(policy) = &mut self.policy else {
            return;
        };
        let effect = policy.apply(now, event);
        if let Some(failure) = policy.fault() {
            self.fault(failure);
            return;
        }
        if effect == Effect::RequestLock {
            match self.status.mode {
                Mode::Armed => {
                    if let Err(error) = self.session.request_lock() {
                        self.fault(Failure::Lock(error));
                        return;
                    }
                }
                Mode::Reading => {
                    policy.preview();
                    if !self
                        .status
                        .calibration
                        .step()
                        .is_some_and(crate::signal::Step::running)
                        && self.status.calibration.capturing().is_none()
                    {
                        self.status.predictions = self.status.predictions.saturating_add(1);
                        self.status.preview = Some(policy.history()[0].reason);
                    }
                }
                Mode::Unavailable(_) => return,
            }
        }
        self.status.rssi = policy.rssi();
        self.status.phase = policy.phase();
        self.status.countdown = policy
            .remaining()
            .map(|d| d.as_secs() + u64::from(d.subsec_nanos() != 0));
        self.status.message = policy.history()[0].reason;
        self.status.paused = policy.paused();
        self.status.rules = policy.rules();
        if !policy.paused() && policy.phase() == Phase::Open && policy.stable_near() {
            self.status.calibration.confirm_return();
        }
        self.status.ready = self.status.limitation.is_none()
            && !policy.paused()
            && policy.phase() == Phase::Open
            && policy.stable_near()
            && self.status.fit == Some(Fit::Good)
            && self.status.calibration.accepts(policy.rules());
    }

    fn list(&mut self, now: Duration) {
        let chosen = self.status.selected.as_ref().map(|d| d.id);
        let listed: Vec<&Candidate> = self
            .catalog
            .iter()
            .filter(|c| c.listed(now) || Some(c.device.id) == chosen)
            .collect();
        // The chosen device keeps its row in silence, but an old level is not a signal.
        self.status.levels = listed
            .iter()
            .filter(|c| c.listed(now))
            .map(|c| (c.device.id, c.level.round() as i16))
            .collect();
        let levels = &self.status.levels;
        self.order
            .retain(|id| listed.iter().any(|c| c.device.id == *id));
        for candidate in &listed {
            if !self.order.contains(&candidate.device.id) {
                self.order.push(candidate.device.id);
            }
        }
        if self
            .ordered
            .is_none_or(|last| now.saturating_sub(last) >= FRESH)
        {
            // Steps of 6 dB, so two devices on the same desk do not keep trading places.
            self.order.sort_by_key(|id| {
                levels
                    .get(id)
                    .map_or(i16::MAX, |level| -level.div_euclid(6))
            });
            self.ordered = Some(now);
        }
        self.status.devices = self
            .order
            .iter()
            .filter_map(|id| listed.iter().find(|c| c.device.id == *id))
            .map(|c| c.device.clone())
            .collect();
        self.status.fit = self.status.selected.as_ref().map(|device| {
            let heard = self
                .catalog
                .iter()
                .any(|c| c.device.id == device.id && c.stable(now));
            match self.status.fit {
                _ if device.rotating => Fit::Rotating,
                Some(Fit::Good) => Fit::Good,
                _ if heard => Fit::Good,
                _ if now.saturating_sub(self.chosen_at) >= PATIENCE => Fit::Sparse,
                _ => Fit::Checking,
            }
        });
    }

    pub fn command(&mut self, command: Command) {
        if matches!(self.status.mode, Mode::Unavailable(_)) {
            return;
        }
        if let Command::Select(id) = command {
            // A replacement policy would forget the outstanding lock deadline. Choosing
            // the same device again must not disarm it or erase its calibration.
            let current = self.status.selected.as_ref();
            if self.status.phase == Phase::Pending || current.is_some_and(|d| d.id == id) {
                return;
            }
        }
        let now = self.clock.now();
        match command {
            Command::Select(id) => {
                // The row may have gone quiet between the last frame and the click.
                // Keep the current observation. The next snapshot drops that row.
                let Some(candidate) = self
                    .catalog
                    .iter()
                    .find(|c| c.device.id == id && c.listed(now))
                else {
                    return;
                };
                self.status.mode = Mode::Reading;
                let paused = self.status.paused;
                self.status.preview = None;
                self.status.selected = Some(candidate.device.clone());
                self.status.fit = None;
                self.chosen_at = now;
                self.status.calibration = Calibration::default();
                self.policy = Some(Policy::new(Reference::Native(id), self.status.rules));
                self.update(now, Event::SystemOpened);
                if paused {
                    self.update(now, Event::Pause(true));
                }
            }
            Command::Configure(rules) => {
                self.status.mode = Mode::Reading;
                if !rules.valid() {
                    self.fault(Failure::Read);
                    return;
                }
                self.status.preview = None;
                self.status.rules = rules;
                self.status.calibration.interrupt();
                self.update(now, Event::Configure(rules));
            }
            Command::Guide if self.policy.is_some() && !self.status.paused => {
                self.status.mode = Mode::Reading;
                self.status.preview = None;
                self.status.calibration.start_guide(now);
                self.status.ready = false;
            }
            Command::CancelGuide if self.status.calibration.step().is_some() => {
                self.status.mode = Mode::Reading;
                self.status.calibration = Calibration::default();
                self.status.ready = false;
            }
            Command::Measure(position) if self.policy.is_some() && !self.status.paused => {
                self.status.mode = Mode::Reading;
                self.status.preview = None;
                self.status.calibration.start(position, now);
                self.status.ready = false;
            }
            Command::Arm if self.status.mode == Mode::Reading => {
                // Recheck freshness when processing the click, not just when rendering it.
                self.update(now, Event::Tick);
                if self.status.ready {
                    self.status.mode = Mode::Armed;
                    self.status.preview = None;
                }
            }
            Command::Pause(pause) => {
                if pause {
                    self.status.calibration.interrupt();
                }
                self.update(now, Event::Pause(pause));
            }
            Command::Disarm => self.status.mode = Mode::Reading,
            _ => {}
        }
    }

    pub fn check_session(&mut self) {
        for notice in self.session.notices(self.status.phase == Phase::Pending) {
            self.notice(notice);
        }
    }

    pub fn notice(&mut self, notice: Notice) {
        self.status.calibration.interrupt();
        match notice {
            Notice::Locked => self.update(self.clock.now(), Event::LockConfirmed),
            // An unlock without the expected preceding lock leaves the outcome unknown.
            Notice::Unlocked if self.status.phase == Phase::Pending => self.fault(Failure::Session),
            Notice::Unlocked => self.update(self.clock.now(), Event::SystemOpened),
            Notice::Failed(error) => self.fault(error),
        }
    }

    /// Runs on the background worker, including while the window is minimized.
    pub fn tick(&mut self) {
        if matches!(self.status.mode, Mode::Unavailable(_)) {
            return;
        }
        let readings = match self.source.poll() {
            Ok(readings) => readings,
            Err(error) => return self.fault(error),
        };
        let now = self.clock.now();
        if now < self.last_tick {
            self.fault(Failure::Session);
            return;
        }
        self.last_tick = now;
        for device in self.source.take_discoveries() {
            if self
                .catalog
                .iter()
                .any(|known| known.device.id == device.id)
            {
                return self.fault(Failure::Identity);
            }
            self.catalog.push(Candidate::new(device));
        }
        for device in self.source.take_names() {
            if let Some(known) = self
                .catalog
                .iter_mut()
                .find(|known| known.device.id == device.id)
            {
                known.device.name.clone_from(&device.name);
            }
            if let Some(selected) = &mut self.status.selected
                && selected.id == device.id
            {
                selected.name = device.name;
            }
        }
        self.status.calibration.expire(now);
        for reading in readings {
            let Reference::Native(id) = reading.device else {
                continue;
            };
            if !reading.valid(reading.device, now) {
                continue;
            }
            let Some(candidate) = self.catalog.iter_mut().find(|c| c.device.id == id) else {
                continue;
            };
            candidate.observe(reading.at, reading.dbm);
            if self.status.selected.as_ref().is_none_or(|d| d.id != id) || self.status.paused {
                continue;
            }
            if self.status.calibration.capturing().is_some() {
                self.status
                    .calibration
                    .record(reading, Reference::Native(id), now);
                if let Some(thresholds) = self.status.calibration.thresholds() {
                    // Use this poll's time for the entire batch. Reading the clock
                    // again here would make the next sample look like a rollback.
                    self.update(
                        now,
                        Event::Configure(Rules {
                            near_dbm: thresholds.near,
                            far_dbm: thresholds.far,
                            ..self.status.rules
                        }),
                    );
                }
            }
            if let Some(policy) = &mut self.policy {
                policy.collect(now, reading);
            }
        }
        self.list(now);
        self.update(now, Event::Tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_labels_cannot_reorder_or_split_an_endpoint_row() {
        assert_eq!(
            Device::from_label(1, "\u{202e}Relógio\n\u{2067}\u{2028}").name,
            "Relógio"
        );
        assert_eq!(
            Device::from_label(2, " \u{061c}\u{2029}\r").name,
            "Aparelho BLE"
        );
        assert_eq!(
            Device::from_label(3, &"á".repeat(150)).name.chars().count(),
            48
        );
    }
}
