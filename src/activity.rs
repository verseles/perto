//! Opt-in, local activity. Closed event codes are the entire payload apart from time.
//! No radio identifiers, signal traces, free text, keys or authentication state.
use crate::{
    monitor::{Mode, Snapshot},
    policy::Phase,
    preferences::{Options, Retention, write_json},
    session::Failure,
};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Read},
    path::PathBuf,
};

const MAX_EVENTS: usize = 256;
const MAX_BYTES: u64 = 64 * 1024;
const VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Started,
    Stopped,
    Selected,
    Calibrated,
    Armed,
    Disarmed,
    Paused,
    Resumed,
    Weak,
    Missing,
    Cancelled,
    Preview,
    Requested,
    Confirmed,
    ExternalLock,
    Opened,
    RadioFault,
    SessionFault,
    IdentityFault,
    LockFault,
}

impl Event {
    pub fn title(self) -> &'static str {
        match self {
            Self::Started => "Observação iniciada",
            Self::Stopped => "Observação encerrada",
            Self::Selected => "Aparelho selecionado",
            Self::Calibrated => "Calibração concluída",
            Self::Armed => "Bloqueio ativado",
            Self::Disarmed => "Somente leitura",
            Self::Paused => "Monitoramento pausado",
            Self::Resumed => "Monitoramento retomado",
            Self::Weak => "Saída por sinal fraco",
            Self::Missing => "Perda de sinal",
            Self::Cancelled => "Saída interrompida",
            Self::Preview => "Previsão de bloqueio",
            Self::Requested => "Bloqueio solicitado",
            Self::Confirmed => "Bloqueio confirmado pelo sistema",
            Self::ExternalLock => "Bloqueio externo",
            Self::Opened => "Sessão aberta pelo sistema",
            Self::RadioFault => "Leitura Bluetooth indisponível",
            Self::SessionFault => "Sessão indisponível",
            Self::IdentityFault => "Aparelho sem referência estável",
            Self::LockFault => "Bloqueio sem confirmação",
        }
    }

    pub fn notification(self) -> Option<&'static str> {
        match self {
            Self::Preview => {
                Some("O Perto teria solicitado o bloqueio. A sessão permanece aberta.")
            }
            Self::Confirmed => Some("O sistema confirmou o bloqueio por afastamento."),
            Self::RadioFault | Self::SessionFault | Self::IdentityFault | Self::LockFault => {
                Some("Monitoramento interrompido. Confira o motivo no Perto.")
            }
            _ => None,
        }
    }

    /// Record decision edges only. Repaints, individual advertisements, countdowns
    /// and every simulated action stay out of this stream.
    pub fn transition(old: &Snapshot, new: &Snapshot) -> Option<Self> {
        if old.mode != new.mode
            && let Mode::Unavailable(failure) = new.mode
        {
            return Some(match failure {
                Failure::Lock(_) => Self::LockFault,
                Failure::Session => Self::SessionFault,
                Failure::Identity | Failure::NoReference => Self::IdentityFault,
                _ => Self::RadioFault,
            });
        }
        // The same device may tell its name later. That is not a new choice.
        let chosen = |s: &Snapshot| s.selected.as_ref().map(|d| d.id);
        if chosen(new).is_some() && chosen(new) != chosen(old) {
            return Some(Self::Selected);
        }
        if old.paused != new.paused {
            return Some(if new.paused {
                Self::Paused
            } else {
                Self::Resumed
            });
        }
        if new.mode != old.mode {
            return Some(if new.mode == Mode::Armed {
                Self::Armed
            } else {
                Self::Disarmed
            });
        }
        if old.predictions != new.predictions {
            return Some(Self::Preview);
        }
        if !old.calibration.complete() && new.calibration.thresholds().is_some() {
            return Some(Self::Calibrated);
        }
        match (old.phase, new.phase) {
            (Phase::Pending, Phase::Password) => Some(Self::Confirmed),
            (Phase::Password, Phase::Open) => Some(Self::Opened),
            (Phase::Leaving, Phase::Open) => Some(Self::Cancelled),
            (a, b) if a == b => None,
            (_, Phase::Password) => Some(Self::ExternalLock),
            (_, Phase::Pending) => Some(Self::Requested),
            (_, Phase::Leaving) if new.rssi.is_none() => Some(Self::Missing),
            (_, Phase::Leaving) => Some(Self::Weak),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    at: i64,
    pub event: Event,
}

impl Entry {
    pub fn local_time(&self) -> String {
        DateTime::from_timestamp(self.at, 0)
            .map(|dt| {
                dt.with_timezone(&Local)
                    .format("%d/%m/%Y · %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u8,
    entries: VecDeque<Entry>,
}

#[derive(Default)]
pub struct History {
    path: Option<PathBuf>,
    entries: VecDeque<Entry>,
    /// A departure that has not led to a decision yet. It stays in memory.
    departure: Option<Entry>,
    error: bool,
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl History {
    pub fn open(path: Option<PathBuf>, options: Options, now: i64) -> Self {
        let mut history = Self {
            path,
            ..Self::default()
        };
        if options.history {
            history.error = history.read().is_err();
            history.expire(options.retention, now);
        }
        history
    }

    fn read(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let file = match fs::File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid());
        }
        let data: File = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if data.version != VERSION || data.entries.len() > MAX_EVENTS {
            return Err(invalid());
        }
        self.entries = data.entries;
        Ok(())
    }

    pub fn entries(&self) -> &VecDeque<Entry> {
        &self.entries
    }
    pub fn failed(&self) -> bool {
        self.error
    }

    fn persist(&mut self) {
        if self.entries.is_empty() {
            return self.clear();
        }
        if let Some(path) = &self.path {
            self.error = write_json(
                path,
                &File {
                    version: VERSION,
                    entries: self.entries.clone(),
                },
            )
            .is_err();
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.departure = None;
        self.error = self.path.as_ref().is_some_and(|path| {
            fs::remove_file(path).is_err_and(|e| e.kind() != io::ErrorKind::NotFound)
        });
    }

    fn prune(&mut self, retention: Retention, now: i64) {
        let cutoff = now.saturating_sub(i64::from(retention.days()) * 86_400);
        self.entries
            .retain(|e| e.at > cutoff && e.at <= now && e.at >= 0);
    }

    pub fn expire(&mut self, retention: Retention, now: i64) -> bool {
        let before = self.entries.len();
        self.prune(retention, now);
        if self.entries.len() == before {
            return false;
        }
        self.persist();
        true
    }

    pub fn push(&mut self, options: Options, event: Event, now: i64) {
        if !options.history || self.error || now < 0 {
            return;
        }
        let entry = Entry { at: now, event };
        // A signal near the limit comes and goes all day. Recording every turn would
        // push the locks and failures out of the list within minutes.
        match event {
            Event::Weak | Event::Missing => {
                self.departure = Some(entry);
                return;
            }
            Event::Cancelled => {
                self.departure = None;
                return;
            }
            _ => {}
        }
        let cause = self.departure.take();
        // A refused request goes straight to the fault.
        if matches!(event, Event::Preview | Event::Requested | Event::LockFault)
            && let Some(cause) = cause
        {
            self.entries.push_front(cause);
        }
        self.entries.push_front(entry);
        self.prune(options.retention, now);
        self.entries.truncate(MAX_EVENTS);
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_expiry_clock_rollback_privacy_and_opt_out() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("activity.json");
        let mut options = Options::default();
        let mut history = History::open(Some(path.clone()), options, 0);
        history.push(options, Event::Started, 20);
        assert!(!path.exists());
        options.history = true;
        history.push(options, Event::Started, 30);
        history.push(options, Event::Preview, 31);
        let encoded = fs::read_to_string(&path).unwrap();
        for forbidden in [
            "address",
            "name",
            "dbm",
            "key",
            "password",
            "rules",
            "session_id",
        ] {
            assert!(!encoded.contains(forbidden));
        }
        let mut history = History::open(Some(path.clone()), options, 86_430);
        assert_eq!(history.entries.len(), 2);
        assert!(history.expire(Retention::Day, 86_430));
        assert_eq!(history.entries[0].event, Event::Preview);
        assert_eq!(history.entries[0].local_time().len(), 22);
        assert!(history.expire(Retention::Day, 29));
        assert!(!path.exists());
        history.push(options, Event::Paused, 123);
        history.clear();
        assert!(!path.exists());
    }

    #[test]
    fn a_late_name_is_not_a_new_selection() {
        let device = |name: &str| crate::monitor::Device {
            id: 1,
            name: name.into(),
            ..Default::default()
        };
        let mut old = Snapshot::new(crate::rules::Rules::default());
        let mut new = old.clone();
        new.selected = Some(device("Aparelho BLE"));
        assert_eq!(Event::transition(&old, &new), Some(Event::Selected));
        old.selected = new.selected.clone();
        new.selected = Some(device("Relógio"));
        assert_eq!(Event::transition(&old, &new), None);
        new.paused = true;
        assert_eq!(Event::transition(&old, &new), Some(Event::Paused));
    }

    #[test]
    fn a_wavering_signal_never_evicts_decisions() {
        let options = Options {
            history: true,
            ..Options::default()
        };
        let mut history = History::default();
        history.push(options, Event::Confirmed, 0);
        for i in 1..1_000 {
            history.push(options, Event::Weak, i);
            history.push(options, Event::Cancelled, i);
        }
        history.push(options, Event::Missing, 1_000);
        history.push(options, Event::Requested, 1_010);
        history.push(options, Event::Weak, 1_020);
        history.push(options, Event::Paused, 1_021);
        history.push(options, Event::Preview, 1_022);
        history.push(options, Event::Missing, 1_030);
        history.push(options, Event::LockFault, 1_040);
        let kept: Vec<_> = history.entries.iter().map(|e| (e.at, e.event)).collect();
        assert_eq!(
            kept,
            [
                (1_040, Event::LockFault),
                (1_030, Event::Missing),
                (1_022, Event::Preview),
                (1_021, Event::Paused),
                (1_010, Event::Requested),
                (1_000, Event::Missing),
                (0, Event::Confirmed),
            ]
        );
    }

    #[test]
    fn cap_and_do_not_overwrite_an_unreadable_or_incompatible_file() {
        let options = Options {
            history: true,
            ..Options::default()
        };
        let mut history = History::default();
        for i in 0..500 {
            history.push(options, Event::Selected, i);
        }
        assert_eq!(history.entries.len(), MAX_EVENTS);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("activity.json");
        for bad in [
            br#"{"version":1,"entries":[{"at":1,"event":"Selected","name":"bad"}]}"#.to_vec(),
            vec![0; MAX_BYTES as usize + 1],
        ] {
            fs::write(&path, &bad).unwrap();
            let mut log = History::open(Some(path.clone()), options, 1);
            assert!(log.failed());
            log.push(options, Event::Preview, 2);
            assert_eq!(fs::read(&path).unwrap(), bad);
            log.clear();
            assert!(!log.failed() && !path.exists());
        }
    }
}
