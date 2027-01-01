//! Live controller. Its inputs cannot express simulated login, time travel or keystrokes.
use crate::{
    clock::Clock,
    policy::{Effect, Event, Phase, Policy},
    rules::Rules,
    session::{Failure, Session},
    signal::{Calibration, FRESH, Position, Reading, Reference},
};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub address: u64,
    pub name: String,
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
    Configure(Rules),
    Arm,
    Disarm,
    Pause(bool),
}

#[derive(Debug, Clone, Copy)]
pub enum Notice {
    Locked,
    Unlocked,
    Failed(Failure),
}

/// An adapter must check its health even when there are no advertisements.
pub trait Source {
    fn poll(&mut self) -> Result<Vec<Reading>, Failure>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub mode: Mode,
    pub devices: Vec<Device>,
    pub selected: Option<Device>,
    pub rssi: Option<i16>,
    pub rules: Rules,
    pub phase: Phase,
    pub message: &'static str,
    pub countdown: Option<u64>,
    /// Retain the latest predicted action through the return to the desk.
    pub preview: Option<&'static str>,
    pub paused: bool,
    pub ready: bool,
    pub calibration: Calibration,
}

impl Snapshot {
    pub fn new(rules: Rules) -> Self {
        Self {
            mode: Mode::Reading,
            devices: Vec::new(),
            selected: None,
            rssi: None,
            rules,
            phase: Phase::Open,
            message: "Procurando anúncios de aparelhos pareados…",
            countdown: None,
            preview: None,
            paused: false,
            ready: false,
            calibration: Calibration::default(),
        }
    }
}

struct Candidate {
    device: Device,
    first: Duration,
    latest: Option<Duration>,
    count: u8,
}

impl Candidate {
    fn observe(&mut self, at: Duration) {
        if self.latest.is_some_and(|last| at <= last) {
            return;
        }
        if self.latest.is_none_or(|last| at - last >= FRESH) {
            self.first = at;
            self.count = 0;
        }
        self.latest = Some(at);
        self.count = self.count.saturating_add(1);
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
}

impl<C: Clock, R: Source, S: Session> Monitor<C, R, S> {
    pub fn new(clock: C, source: R, session: S, paired: Vec<Device>, rules: Rules) -> Self {
        let catalog = paired
            .into_iter()
            .map(|device| Candidate {
                device,
                first: Duration::ZERO,
                latest: None,
                count: 0,
            })
            .collect();
        Self {
            last_tick: clock.now(),
            clock,
            source,
            session,
            catalog,
            policy: None,
            status: Snapshot::new(rules),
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
                    self.status.preview = Some(policy.history()[0].reason);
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
        self.status.ready = !policy.paused()
            && policy.phase() == Phase::Open
            && policy.stable_near()
            && self.status.calibration.accepts(policy.rules());
    }

    pub fn command(&mut self, command: Command) {
        if matches!(self.status.mode, Mode::Unavailable(_)) {
            return;
        }
        if let Command::Select(address) = command {
            // A replacement policy would forget the outstanding lock deadline. Choosing
            // the same device again must not disarm it or erase its calibration.
            let current = self.status.selected.as_ref();
            if self.status.phase == Phase::Pending || current.is_some_and(|d| d.address == address)
            {
                return;
            }
        }
        let now = self.clock.now();
        match command {
            Command::Select(address) => {
                // The row may have gone quiet between the last frame and the click.
                // Keep the current observation. The next snapshot drops that row.
                let Some(candidate) = self
                    .catalog
                    .iter()
                    .find(|c| c.device.address == address && c.stable(now))
                else {
                    return;
                };
                self.status.mode = Mode::Reading;
                let paused = self.status.paused;
                self.status.preview = None;
                self.status.selected = Some(candidate.device.clone());
                self.status.calibration = Calibration::default();
                self.policy = Some(Policy::new(
                    Reference::PublicAddress(address),
                    self.status.rules,
                ));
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
                self.update(now, Event::Configure(rules));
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
        self.status.calibration.expire(now);
        for reading in readings {
            let Reference::PublicAddress(address) = reading.device else {
                continue;
            };
            if !reading.valid(reading.device, now) {
                continue;
            }
            let Some(candidate) = self
                .catalog
                .iter_mut()
                .find(|c| c.device.address == address)
            else {
                continue;
            };
            candidate.observe(reading.at);
            if self
                .status
                .selected
                .as_ref()
                .is_none_or(|d| d.address != address)
                || self.status.paused
            {
                continue;
            }
            if self.status.calibration.capturing().is_some() {
                self.status
                    .calibration
                    .record(reading, Reference::PublicAddress(address), now);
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
        self.status.devices = self
            .catalog
            .iter()
            .filter(|c| c.stable(now))
            .map(|c| c.device.clone())
            .collect();
        self.update(now, Event::Tick);
    }
}
