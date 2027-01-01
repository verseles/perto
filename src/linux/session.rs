//! Verify the calling process's local graphical session and its own screen locker.
//! Submitting Lock is separate from observing both LockedHint and GetActive.
use super::{BUS, BUS_PATH, BootClock, PROPERTIES, TIMEOUT, owner, watch_owner};
use crate::{
    clock::Clock,
    session::{Failure, Limitation, LockError, Notice, Session},
    worker::QueueState,
};
use rune_dbus::{Connection, MatchRule, ObjectPath, SubscriptionId, Value, VarDict};
use std::{sync::Arc, time::Duration};

const LOGIN: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const ROOT: &str = "/org/freedesktop/login1";
const SESSION: &str = "org.freedesktop.login1.Session";
const USER: &str = "org.freedesktop.login1.User";
const GNOME: &str = "org.gnome.ScreenSaver";
const KDE: &str = "org.freedesktop.ScreenSaver";
/// A cold session service can take a while to claim its name.
const ACTIVATION: Duration = Duration::from_secs(5);
/// A loaded desktop can leave its locker silent for a while without losing it.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
struct Locker {
    service: &'static str,
    paths: &'static [&'static str],
}

fn desktop(name: &str) -> Result<Locker, Limitation> {
    for part in name.split(':') {
        match part.to_ascii_uppercase().as_str() {
            "GNOME" => {
                return Ok(Locker {
                    service: GNOME,
                    paths: &["/org/gnome/ScreenSaver"],
                });
            }
            "KDE" => {
                return Ok(Locker {
                    service: KDE,
                    paths: &["/org/freedesktop/ScreenSaver", "/ScreenSaver"],
                });
            }
            _ => {}
        }
    }
    Err(Limitation::Desktop)
}

fn uid() -> u32 {
    // SAFETY: geteuid has no arguments or memory preconditions.
    unsafe { libc::geteuid() }
}

fn locked(props: &VarDict, expected_id: Option<&str>) -> Result<bool, Limitation> {
    let user = props
        .get("User")
        .and_then(Value::as_struct)
        .and_then(|fields| fields.first())
        .and_then(Value::as_u32);
    let string = |key| props.get(key).and_then(Value::as_str);
    let boolean = |key| props.get(key).and_then(Value::as_bool);
    if user != Some(uid())
        || expected_id.is_some_and(|id| string("Id") != Some(id))
        || !matches!(string("Type"), Some("wayland" | "x11"))
        || string("Class") != Some("user")
        || boolean("Active") != Some(true)
        || boolean("Remote") != Some(false)
    {
        return Err(Limitation::Logind);
    }
    boolean("LockedHint").ok_or(Limitation::Logind)
}

/// Find the session this process belongs to, and the ID it must report if known.
fn resolve<'a>(
    bus: &Connection,
    peer: &str,
    session_id: Option<&'a str>,
) -> rune_dbus::Result<(ObjectPath, Option<&'a str>)> {
    let pid = std::process::id();
    let owned = bus.call(
        Some(peer),
        ROOT,
        Some(MANAGER),
        "GetSessionByPID",
        &(pid,),
        TIMEOUT,
    );
    if let Ok(path) = owned {
        return Ok((path, session_id));
    }
    // Desktops start apps from the systemd user manager, outside the session's
    // cgroup. Its environment may name the session.
    if let Some(id) = session_id
        && let Ok(path) = bus.call(
            Some(peer),
            ROOT,
            Some(MANAGER),
            "GetSession",
            &(id,),
            TIMEOUT,
        )
    {
        return Ok((path, Some(id)));
    }
    // GNOME removes that variable. Like GNOME Shell, ask for the user's graphical
    // session. The caller still has to verify that it is local, active and ours.
    let user: ObjectPath = bus.call(
        Some(peer),
        ROOT,
        Some(MANAGER),
        "GetUser",
        &(uid(),),
        TIMEOUT,
    )?;
    let display: Value = bus.call(
        Some(peer),
        user.as_str(),
        Some(PROPERTIES),
        "Get",
        &(USER, "Display"),
        TIMEOUT,
    )?;
    display
        .as_struct()
        .and_then(|fields| fields.get(1))
        .and_then(Value::as_object_path)
        .filter(|path| path.as_str() != "/")
        .map(|path| (path.clone(), None))
        .ok_or_else(|| rune_dbus::Error::Protocol("no graphical session".into()))
}

struct Login {
    bus: Connection,
    peer: String,
    path: ObjectPath,
    replaced: SubscriptionId,
    power: SubscriptionId,
    changes: SubscriptionId,
}

impl Login {
    fn connect(bus: Connection, session_id: Option<&str>) -> Result<Self, Limitation> {
        let err = |_| Limitation::Logind;
        let replaced = watch_owner(&bus, LOGIN).map_err(err)?;
        let peer = owner(&bus, LOGIN).map_err(err)?;
        let (path, expected_id) = resolve(&bus, &peer, session_id).map_err(err)?;
        let power = bus
            .subscribe(
                MatchRule::signal()
                    .sender(&peer)
                    .interface(MANAGER)
                    .path(ROOT),
                TIMEOUT,
            )
            .map_err(err)?;
        let changes = bus
            .subscribe(
                MatchRule::signal()
                    .sender(&peer)
                    .interface(PROPERTIES)
                    .path(path.as_str())
                    .member("PropertiesChanged")
                    .arg(0, SESSION),
                TIMEOUT,
            )
            .map_err(err)?;
        let login = Self {
            bus,
            peer,
            path,
            replaced,
            power,
            changes,
        };
        if locked(&login.properties()?, expected_id)? {
            return Err(Limitation::Logind);
        }
        Ok(login)
    }

    fn properties(&self) -> Result<VarDict, Limitation> {
        self.bus
            .call(
                Some(&self.peer),
                self.path.as_str(),
                Some(PROPERTIES),
                "GetAll",
                &(SESSION,),
                TIMEOUT,
            )
            .map_err(|_| Limitation::Logind)
    }

    fn refresh(&self) -> Result<bool, Failure> {
        self.bus.pump_incoming().map_err(|_| Failure::Session)?;
        if self.bus.try_next_signal(self.replaced).is_some() {
            return Err(Failure::Session);
        }
        while let Some(signal) = self.bus.try_next_signal(self.power) {
            match signal.header.member.as_deref() {
                Some("PrepareForSleep" | "PrepareForShutdown") => return Err(Failure::Session),
                Some("SessionRemoved") => {
                    let (_, path): (String, ObjectPath) =
                        signal.decode_body().map_err(|_| Failure::Session)?;
                    if self.path == path {
                        return Err(Failure::Session);
                    }
                }
                _ => {}
            }
        }
        let mut changed = false;
        while let Some(signal) = self.bus.try_next_signal(self.changes) {
            let (_, fields, invalidated): (String, VarDict, Vec<String>) =
                signal.decode_body().map_err(|_| Failure::Session)?;
            if fields
                .get("Active")
                .is_some_and(|v| v.as_bool() != Some(true))
                || ["Active", "Remote", "User", "Type", "Class", "LockedHint"]
                    .iter()
                    .any(|field| invalidated.iter().any(|key| key == field))
            {
                return Err(Failure::Session);
            }
            changed = true;
        }
        Ok(changed)
    }
}

struct Saver {
    bus: Connection,
    peer: String,
    interface: &'static str,
    path: &'static str,
    replaced: SubscriptionId,
    changes: SubscriptionId,
}

impl Saver {
    fn connect(bus: Connection, locker: Locker) -> Result<Self, Limitation> {
        let interface = locker.service;
        let err = |_| Limitation::Locker;
        // GNOME starts this service on demand, and asking who owns the name does not
        // count as demand. A locker that cannot be activated must already be running.
        let _ = bus.call::<_, u32>(
            Some(BUS),
            BUS_PATH,
            Some(BUS),
            "StartServiceByName",
            &(interface, 0u32),
            ACTIVATION,
        );
        let replaced = watch_owner(&bus, interface).map_err(err)?;
        let peer = owner(&bus, interface).map_err(err)?;
        let user: u32 = bus
            .call(
                Some(BUS),
                BUS_PATH,
                Some(BUS),
                "GetConnectionUnixUser",
                &(&peer,),
                TIMEOUT,
            )
            .map_err(err)?;
        if user != uid() {
            return Err(Limitation::Locker);
        }
        let path = locker
            .paths
            .iter()
            .copied()
            .find(|path| {
                matches!(
                    bus.call::<_, bool>(
                        Some(&peer),
                        path,
                        Some(interface),
                        "GetActive",
                        &(),
                        TIMEOUT
                    ),
                    Ok(false)
                )
            })
            .ok_or(Limitation::Locker)?;
        let changes = bus
            .subscribe(
                MatchRule::signal()
                    .sender(&peer)
                    .interface(interface)
                    .path(path)
                    .member("ActiveChanged"),
                TIMEOUT,
            )
            .map_err(err)?;
        Ok(Self {
            bus,
            peer,
            path,
            interface,
            replaced,
            changes,
        })
    }

    /// `None` means that the locker did not answer in time.
    fn active(&self) -> Result<Option<bool>, Failure> {
        match self.bus.call(
            Some(&self.peer),
            self.path,
            Some(self.interface),
            "GetActive",
            &(),
            TIMEOUT,
        ) {
            Ok(active) => Ok(Some(active)),
            Err(rune_dbus::Error::TimedOut) => Ok(None),
            Err(_) => Err(Failure::Session),
        }
    }

    fn refresh(&self) -> Result<bool, Failure> {
        self.bus.pump_incoming().map_err(|_| Failure::Session)?;
        if self.bus.try_next_signal(self.replaced).is_some() {
            return Err(Failure::Session);
        }
        let mut changed = false;
        while self.bus.try_next_signal(self.changes).is_some() {
            changed = true;
        }
        Ok(changed)
    }
}

struct Local {
    login: Login,
    saver: Saver,
    locked: bool,
    checked: Duration,
    mismatch: Option<Duration>,
    silent: Option<Duration>,
}

impl Local {
    fn open() -> Result<Self, Limitation> {
        let locker = desktop(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())?;
        let id = std::env::var("XDG_SESSION_ID")
            .ok()
            .filter(|s| !s.is_empty());
        let login = Login::connect(
            Connection::system_timeout(TIMEOUT).map_err(|_| Limitation::Logind)?,
            id.as_deref(),
        )?;
        let saver = Saver::connect(
            Connection::session_timeout(TIMEOUT).map_err(|_| Limitation::Locker)?,
            locker,
        )?;
        Ok(Self::new(login, saver))
    }

    fn new(login: Login, saver: Saver) -> Self {
        Self {
            login,
            saver,
            locked: false,
            checked: BootClock.now(),
            mismatch: None,
            silent: None,
        }
    }

    fn hint(&self) -> Result<bool, Failure> {
        self.login
            .properties()
            .and_then(|p| locked(&p, None))
            .map_err(|_| Failure::Session)
    }

    fn poll(&mut self, pending: bool) -> Result<Option<Notice>, Failure> {
        let session_changed = self.login.refresh()?;
        let saver_changed = self.saver.refresh()?;
        let now = BootClock.now();
        if !pending
            && !session_changed
            && !saver_changed
            && self.mismatch.is_none()
            && now.saturating_sub(self.checked) < Duration::from_secs(2)
        {
            return Ok(None);
        }
        self.checked = now;
        let hint = self.hint()?;
        let Some(active) = self.saver.active()? else {
            // Only answers can disagree.
            self.mismatch = None;
            let start = *self.silent.get_or_insert(now);
            if !pending && now.saturating_sub(start) >= PATIENCE {
                return Err(Failure::Session);
            }
            return Ok(None);
        };
        self.silent = None;
        if hint != active {
            // A screen can stay blank without being locked for as long as the
            // desktop's lock delay. The policy has its own deadline for a request.
            if active || pending {
                self.mismatch = None;
                return Ok(None);
            }
            // The compositor and logind can update in either order.
            let start = *self.mismatch.get_or_insert(now);
            if now.saturating_sub(start) >= Duration::from_secs(2) {
                return Err(Failure::Session);
            }
            return Ok(None);
        }
        self.mismatch = None;
        if self.locked == active {
            return Ok(None);
        }
        self.locked = active;
        Ok(Some(if active {
            Notice::Locked
        } else {
            Notice::Unlocked
        }))
    }
}

pub(super) struct Desktop {
    local: Result<Local, Limitation>,
    queue: Arc<QueueState>,
}

impl Desktop {
    pub(super) fn open(queue: Arc<QueueState>) -> Self {
        Self {
            local: Local::open(),
            queue,
        }
    }
}

impl Session for Desktop {
    fn limitation(&self) -> Option<Limitation> {
        self.local.as_ref().err().copied()
    }

    fn notices(&mut self, pending: bool) -> Vec<Notice> {
        let Ok(local) = &mut self.local else {
            return Vec::new();
        };
        match local.poll(pending) {
            Ok(event) => event.into_iter().collect(),
            Err(fault) => vec![Notice::Failed(fault)],
        }
    }

    fn request_lock(&mut self) -> Result<(), LockError> {
        let local = self.local.as_mut().map_err(|_| LockError::Denied)?;
        // Drain boundaries first. An unrelated change, such as the idle hint, must not
        // turn into a refusal. A blanked screen still needs to be locked.
        if local.locked
            || local.login.refresh().is_err()
            || local.saver.refresh().is_err()
            || local.hint() != Ok(false)
        {
            return Err(LockError::Denied);
        }
        if !self.queue.current() {
            return Err(LockError::Cancelled);
        }
        let locker = &local.saver;
        let reply = locker.bus.call(
            Some(&locker.peer),
            locker.path,
            Some(locker.interface),
            "Lock",
            &(),
            TIMEOUT,
        );
        match reply {
            // GNOME answers only after its lock animation, or never if the screen was
            // already blank. The request was sent. Confirmation decides the outcome.
            Ok(()) | Err(rune_dbus::Error::TimedOut) => Ok(()),
            Err(error) if error.error_name() == Some("org.freedesktop.DBus.Error.AccessDenied") => {
                Err(LockError::Denied)
            }
            Err(_) => Err(LockError::Failed),
        }
    }
}

#[cfg(test)]
mod tests;
