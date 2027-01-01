//! The experiment owns a virtual clock and acknowledges its own requests.
//! It cannot receive a session adapter or send an event to the native worker.
use crate::{
    clock::{Clock, VirtualClock},
    policy::{Effect, Event, Phase, Policy},
    preferences::Example,
    rules::{Rules, Shortcut},
    session::{Boundary, Failure},
    signal::{Calibration, Position, Reading, Reference, SAMPLES, Step, WALK_SECONDS},
};
use std::{collections::HashSet, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Desk,
    Middle,
    Away,
    Lost,
}

impl Level {
    fn dbm(self, example: Example, rules: Rules) -> Option<i16> {
        match (self, example) {
            (Self::Desk, Example::Watch) => Some(-48),
            (Self::Desk, Example::Phone) => Some(-53),
            (Self::Away, Example::Watch) => Some(-81),
            (Self::Away, Example::Phone) => Some(-85),
            (Self::Middle, _) => Some((rules.near_dbm + rules.far_dbm) / 2),
            (Self::Lost, _) => None,
        }
    }
}

pub fn measure(calibration: &mut Calibration, position: Position, example: Example) {
    let (level, start) = match position {
        Position::Desk => (Level::Desk, 0),
        Position::Away => (Level::Away, 10),
    };
    calibration.start(position, Duration::from_secs(start));
    measure_series(calibration, example, level, start);
}

/// Advance the same guide without sleeping or reading a real clock.
pub fn guide(calibration: &mut Calibration, example: Example) {
    match calibration.step() {
        Some(Step::Walk(_)) => {
            let start = SAMPLES as u64 - 1 + WALK_SECONDS;
            calibration.expire(Duration::from_secs(start));
            measure_series(calibration, example, Level::Away, start);
        }
        Some(Step::Return) => calibration.confirm_return(),
        _ => {
            calibration.start_guide(Duration::ZERO);
            measure_series(calibration, example, Level::Desk, 0);
        }
    }
}

fn measure_series(calibration: &mut Calibration, example: Example, level: Level, start: u64) {
    let device = Reference::Example(example);
    let base = level.dbm(example, Rules::default()).unwrap();
    const DRIFT: [i16; SAMPLES] = [1, -1, 2, 0, -2, 1, -1];
    for (i, delta) in DRIFT.iter().enumerate() {
        let at = Duration::from_secs(start + i as u64);
        calibration.record(
            Reading {
                device,
                at,
                dbm: base + delta,
            },
            device,
            at,
        );
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Authenticate,
    Move(Level),
    Advance(u32),
    Sleep(u32),
    Reset(Boundary),
    RadioOff,
    Pause(bool),
    Change(Example),
    Configure(Rules),
}

#[derive(Debug)]
pub struct Simulator {
    policy: Policy,
    clock: VirtualClock,
    example: Example,
    level: Level,
    focused: bool,
    held: HashSet<String>,
}

impl Simulator {
    pub fn new(example: Example, rules: Rules) -> Self {
        let mut sim = Self {
            policy: Policy::new(Reference::Example(example), rules),
            clock: VirtualClock::default(),
            example,
            level: Level::Desk,
            focused: false,
            held: HashSet::new(),
        };
        sim.sample();
        sim
    }

    pub fn now(&self) -> Duration {
        self.clock.now()
    }
    pub fn policy(&self) -> &Policy {
        &self.policy
    }
    pub fn level(&self) -> Level {
        self.level
    }

    /// The virtual transmitter has a known level even immediately after a rule
    /// edit clears the median. Displaying it must not feed the policy evidence
    /// or advance the clock. Real devices never use this path.
    pub fn displayed_rssi(&self) -> Option<i16> {
        if self.policy.paused() || self.policy.fault().is_some() {
            return None;
        }
        self.policy
            .rssi()
            .or_else(|| self.level.dbm(self.example, self.policy.rules()))
    }

    fn send(&mut self, event: Event) {
        let now = self.now();
        if self.policy.apply(now, event) == Effect::RequestLock {
            self.policy.apply(now, Event::LockConfirmed);
        }
    }

    fn sample(&mut self) {
        if let Some(dbm) = self.level.dbm(self.example, self.policy.rules()) {
            self.send(Event::Sample(Reading {
                device: Reference::Example(self.example),
                at: self.now(),
                dbm,
            }));
        } else {
            self.send(Event::Tick);
        }
    }

    fn advance(&mut self, seconds: u32) {
        for _ in 0..seconds {
            self.clock.advance(Duration::from_secs(1));
            self.sample();
        }
    }

    pub fn act(&mut self, action: Action) {
        match action {
            Action::Authenticate => {
                self.send(Event::SimulatedPassword);
                self.advance(u32::from(self.policy.rules().return_seconds) + 1);
            }
            Action::Move(level) => {
                self.level = level;
                if level == Level::Lost {
                    self.send(Event::Lost);
                } else {
                    // Two consecutive observations normally turn the three-second median.
                    self.advance(2);
                }
            }
            Action::Advance(seconds) => self.advance(seconds),
            Action::Sleep(seconds) => {
                self.clock.advance(Duration::from_secs(seconds.into()));
                self.send(Event::Suspend);
            }
            Action::Reset(cause) => self.send(Event::Reset(cause)),
            Action::RadioOff => self.send(Event::Failure(Failure::Radio)),
            Action::Pause(value) => self.send(Event::Pause(value)),
            Action::Change(example) => {
                self.example = example;
                self.level = Level::Desk;
                self.send(Event::Change(Reference::Example(example)));
                self.sample();
            }
            Action::Configure(rules) => self.send(Event::Configure(rules)),
        }
    }

    pub fn focus(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.held.clear();
        }
    }

    /// The UI passes an identity only for the lifetime of a press. History never contains keys.
    pub fn key_down(&mut self, id: &str, shortcut: Option<Shortcut>, repeat: bool) -> bool {
        if !self.focused || repeat || !self.held.insert(id.into()) {
            return false;
        }
        if self.policy.phase() != Phase::AwaitKey {
            return false;
        }
        self.send(Event::FreshKey(shortcut));
        self.policy.phase() == Phase::Open
    }

    pub fn key_up(&mut self, id: &str) {
        self.held.remove(id);
    }
}
