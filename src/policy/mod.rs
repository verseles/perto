//! Pure, explicitly clocked state machine. No threads, I/O or native handles.
mod proximity;

use crate::{
    rules::{ReturnMode, Rules, Shortcut},
    session::{Boundary, Failure, LockError},
    signal::{Filter, Reading, Reference},
};
use std::{collections::VecDeque, time::Duration};

pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);
const HISTORY: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Open,
    Leaving,
    Pending,
    Locked,
    Returning,
    AwaitKey,
    Password,
}

impl Phase {
    pub fn title(self) -> &'static str {
        match self {
            Self::Open => "Sessão aberta",
            Self::Leaving => "Aguardando saída",
            Self::Pending => "Bloqueio solicitado",
            Self::Locked => "Bloqueada por afastamento",
            Self::Returning => "Confirmando retorno",
            Self::AwaitKey => "Aguardando tecla",
            Self::Password => "Senha obrigatória",
        }
    }

    fn can_return(self) -> bool {
        matches!(self, Self::Locked | Self::Returning | Self::AwaitKey)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Event {
    Sample(Reading),
    Tick,
    Lost,
    Failure(Failure),
    Reset(Boundary),
    Suspend,
    Change(Reference),
    Configure(Rules),
    Pause(bool),
    LockConfirmed,
    /// An OS unlock notification does not reveal how the user authenticated.
    SystemOpened,
    SimulatedPassword,
    /// Only a focused simulator can generate a fresh (not held or repeated) key.
    FreshKey(Option<Shortcut>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    None,
    RequestLock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub at: Duration,
    pub phase: Phase,
    pub reason: &'static str,
}

#[derive(Debug)]
pub struct Policy {
    reference: Reference,
    rules: Rules,
    now: Duration,
    phase: Phase,
    filter: Filter,
    /// Only a new simulated password can set this. Expiration clears it permanently.
    password_at: Option<Duration>,
    departed_at: Option<Duration>,
    requested_at: Option<Duration>,
    near_since: Option<Duration>,
    present: bool,
    lost: bool,
    paused: bool,
    fault: Option<Failure>,
    history: VecDeque<Record>,
}

impl Policy {
    pub fn new(reference: Reference, rules: Rules) -> Self {
        assert!(rules.valid());
        let mut policy = Self {
            reference,
            rules,
            phase: Phase::Password,
            now: Duration::ZERO,
            filter: Filter::default(),
            password_at: None,
            departed_at: None,
            requested_at: None,
            near_since: None,
            present: false,
            lost: false,
            paused: false,
            fault: None,
            history: VecDeque::new(),
        };
        policy.note(Phase::Password, Boundary::Boot.reason());
        policy
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn rules(&self) -> Rules {
        self.rules
    }
    pub fn reference(&self) -> Reference {
        self.reference
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn fault(&self) -> Option<Failure> {
        self.fault
    }
    pub fn present(&self) -> bool {
        self.present
    }
    pub fn rssi(&self) -> Option<i16> {
        self.filter.median()
    }

    /// Arming needs a current uninterrupted run of near samples. The hysteresis
    /// latch alone can still be true while the latest readings are in the gap.
    pub(crate) fn stable_near(&self) -> bool {
        self.present
            && self
                .near_since
                .zip(self.filter.last())
                .is_some_and(|(start, last)| {
                    last.at.saturating_sub(start) >= self.rules.return_delay()
                        && self.rssi().is_some_and(|v| v >= self.rules.near_dbm)
                })
    }
    pub fn history(&self) -> &VecDeque<Record> {
        &self.history
    }

    pub fn remaining(&self) -> Option<Duration> {
        let (since, delay) = match self.phase {
            Phase::Leaving => (self.departed_at?, self.rules.exit_delay()),
            Phase::Returning => (self.near_since?, self.rules.return_delay()),
            Phase::Pending => (self.requested_at?, CONFIRM_TIMEOUT),
            _ => return None,
        };
        Some(delay.saturating_sub(self.now.saturating_sub(since)))
    }

    fn note(&mut self, phase: Phase, reason: &'static str) {
        self.phase = phase;
        if self.history.len() == HISTORY {
            self.history.pop_back();
        }
        self.history.push_front(Record {
            at: self.now,
            phase,
            reason,
        });
    }

    fn forget_signal(&mut self) {
        self.filter.reset(self.now);
        self.near_since = None;
        self.present = false;
        self.lost = false;
    }

    fn reset(&mut self, phase: Phase, reason: &'static str) {
        self.forget_signal();
        self.departed_at = None;
        self.requested_at = None;
        self.password_at = None;
        self.note(phase, reason);
    }

    fn require_password(&mut self, why: &'static str) {
        self.password_at = None;
        if self.phase.can_return() {
            self.reset(Phase::Password, why);
        } else {
            // Do not lock an open session or mistake a request for confirmation.
            self.note(self.phase, why);
        }
    }

    fn check_limits(&mut self) {
        let Some(auth) = self.password_at else { return };
        if self.now - auth >= self.rules.validity() {
            self.require_password("Validade da senha esgotada. O próximo acesso exige senha.");
        } else if self
            .departed_at
            .is_some_and(|t| self.now - t >= self.rules.absence())
        {
            self.require_password("Tempo máximo de ausência atingido. Use a senha.");
        }
    }

    fn fail(&mut self, failure: Failure) {
        self.fault = Some(failure);
        let phase = if self.phase.can_return() || self.phase == Phase::Password {
            Phase::Password
        } else {
            Phase::Open
        };
        self.reset(phase, failure.message());
    }

    fn interrupt(&mut self, reason: &'static str) {
        self.forget_signal();
        match self.phase {
            Phase::Leaving => {
                self.departed_at = None;
                self.note(Phase::Open, reason);
            }
            Phase::Returning | Phase::AwaitKey => self.note(Phase::Locked, reason),
            _ => self.note(self.phase, reason),
        }
    }

    fn configure(&mut self, rules: Rules) {
        if !rules.valid() {
            self.fail(Failure::Read);
            return;
        }
        let old = self.rules;
        self.rules = rules;
        self.check_limits();
        if self.phase.can_return() && rules.password_only() {
            self.require_password("A regra de retorno exige senha.");
        } else if old.far_dbm != rules.far_dbm
            || old.near_dbm != rules.near_dbm
            || old.exit_seconds != rules.exit_seconds
            || old.return_seconds != rules.return_seconds
            || old.mode != rules.mode
            || old.shortcut != rules.shortcut
        {
            self.interrupt("Regras alteradas. Aguardando novas leituras.");
        }
    }

    pub(crate) fn preview(&mut self) {
        self.reset(
            Phase::Open,
            "Somente leitura. O Perto teria solicitado o bloqueio.",
        );
    }

    fn confirm(&mut self) {
        if self.phase != Phase::Pending {
            self.reset(
                Phase::Password,
                "Bloqueio externo. Autentique-se no sistema.",
            );
        } else if self.password_at.is_none() || self.rules.password_only() || self.lost {
            self.reset(
                Phase::Password,
                "Bloqueio confirmado. O retorno exige autenticação.",
            );
        } else {
            self.requested_at = None;
            self.forget_signal();
            self.note(
                Phase::Locked,
                "Saída confirmada. Aguardando novas leituras.",
            );
        }
    }

    fn reopen(&mut self, reason: &'static str) {
        // Bluetooth never changes password_at.
        self.departed_at = None;
        self.near_since = None;
        self.present = true;
        self.note(Phase::Open, reason);
    }

    fn key(&mut self, key: Option<Shortcut>) {
        if self.phase != Phase::AwaitKey || self.paused || self.fault.is_some() {
            return;
        }
        match self.rules.mode {
            ReturnMode::Any => self.reopen("Retorno simulado com uma nova tecla."),
            ReturnMode::Specific if key.is_some() && key == self.rules.shortcut => {
                self.reopen("Retorno simulado com a tecla escolhida.");
            }
            _ => self.note(
                Phase::AwaitKey,
                "Tecla diferente da escolhida. Tente novamente.",
            ),
        }
    }

    /// Apply one event. `now` is the receipt time, distinct from a sample's measurement time.
    pub fn apply(&mut self, now: Duration, event: Event) -> Effect {
        self.consume(now, event);
        self.request_if_due()
    }

    /// Defer a live decision until the entire poll has been processed. A more
    /// recent observation in that very batch may interrupt the departure.
    pub(crate) fn collect(&mut self, now: Duration, sample: Reading) {
        self.consume(now, Event::Sample(sample));
    }

    fn consume(&mut self, now: Duration, event: Event) {
        if now < self.now {
            self.now = now;
            self.filter = Filter::default();
            self.reset(Phase::Password, Boundary::Unknown.reason());
            return;
        }
        self.now = now;
        // Check the *previous* limits before applying settings or processing key presses.
        self.check_limits();
        if self
            .requested_at
            .is_some_and(|t| now - t >= CONFIRM_TIMEOUT)
        {
            self.fail(Failure::Lock(LockError::Timeout));
        }
        if let Some(last) = self.filter.expire(now) {
            self.missing(last);
        }
        match event {
            Event::SimulatedPassword => {
                self.reset(Phase::Open, "Autenticação simulada por senha.");
                self.password_at = Some(now);
            }
            Event::SystemOpened => self.reset(
                Phase::Open,
                "Sessão aberta pelo sistema. Aguardando presença.",
            ),
            Event::Reset(cause) => {
                if cause == Boundary::Restart {
                    self.fault = None;
                }
                self.reset(Phase::Password, cause.reason());
            }
            Event::Suspend if self.rules.password_on_wake => {
                self.reset(Phase::Password, "Retorno da suspensão. Use a senha.");
            }
            Event::Suspend => self.interrupt("Suspensão. Aguardando novas leituras."),
            Event::Change(device) => {
                self.reference = device;
                self.fault = None;
                self.filter = Filter::default();
                self.reset(Phase::Password, "Aparelho alterado. Use a senha.");
            }
            Event::Configure(rules) => self.configure(rules),
            Event::Pause(paused) => {
                self.paused = paused;
                self.interrupt(if paused {
                    "Monitoramento pausado."
                } else {
                    "Monitoramento retomado. Aguardando presença."
                });
            }
            Event::Failure(failure) => self.fail(failure),
            Event::LockConfirmed => self.confirm(),
            Event::FreshKey(key) => self.key(key),
            Event::Sample(sample) if !self.paused && self.fault.is_none() => {
                if self.filter.push(sample, self.reference, now) {
                    self.measure(sample);
                }
            }
            Event::Lost => {
                self.filter.reset(now);
                self.missing(now);
            }
            Event::Sample(_) | Event::Tick => {}
        }
    }
}
