//! Values shared by the simulator and the observation policy.
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnMode {
    Specific,
    Any,
    Automatic,
    Password,
}

impl ReturnMode {
    pub const ALL: [Self; 4] = [Self::Specific, Self::Any, Self::Automatic, Self::Password];

    pub fn title(self) -> &'static str {
        match self {
            Self::Specific => "Tecla específica",
            Self::Any => "Qualquer tecla",
            Self::Automatic => "Automaticamente",
            Self::Password => "Somente senha",
        }
    }
}

/// A small allowlist avoids recording arbitrary input in preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shortcut {
    Space,
    Enter,
    P,
    F8,
}

impl Shortcut {
    pub const ALL: [Self; 4] = [Self::Space, Self::Enter, Self::P, Self::F8];

    pub fn title(self) -> &'static str {
        match self {
            Self::Space => "Espaço",
            Self::Enter => "Enter",
            Self::P => "P",
            Self::F8 => "F8",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub far_dbm: i16,
    pub near_dbm: i16,
    pub exit_seconds: u16,
    pub return_seconds: u16,
    pub validity_hours: u16,
    pub absence_minutes: u16,
    pub password_on_wake: bool,
    pub mode: ReturnMode,
    pub shortcut: Option<Shortcut>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            far_dbm: -72,
            near_dbm: -58,
            exit_seconds: 10,
            return_seconds: 3,
            validity_hours: 8,
            absence_minutes: 30,
            password_on_wake: true,
            mode: ReturnMode::Specific,
            shortcut: Some(Shortcut::Space),
        }
    }
}

impl Rules {
    pub const GAP: i16 = 6;
    pub const MIN_DBM: i16 = -100;
    pub const MAX_DBM: i16 = -20;

    pub fn valid(self) -> bool {
        (Self::MIN_DBM..=Self::MAX_DBM).contains(&self.far_dbm)
            && (Self::MIN_DBM..=Self::MAX_DBM).contains(&self.near_dbm)
            && self.near_dbm - self.far_dbm >= Self::GAP
            && (1..=120).contains(&self.exit_seconds)
            && (1..=60).contains(&self.return_seconds)
            && (1..=168).contains(&self.validity_hours)
            && (1..=1440).contains(&self.absence_minutes)
    }

    pub fn exit_delay(self) -> Duration {
        Duration::from_secs(self.exit_seconds.into())
    }

    pub fn return_delay(self) -> Duration {
        Duration::from_secs(self.return_seconds.into())
    }

    pub fn validity(self) -> Duration {
        Duration::from_secs(u64::from(self.validity_hours) * 3600)
    }

    pub fn absence(self) -> Duration {
        Duration::from_secs(u64::from(self.absence_minutes) * 60)
    }

    pub fn password_only(self) -> bool {
        self.mode == ReturnMode::Password
            || (self.mode == ReturnMode::Specific && self.shortcut.is_none())
    }
}
