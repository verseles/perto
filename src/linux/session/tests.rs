//! Private bus only. No system/session bus, desktop lock, hardware or login configuration.
use super::*;
use crate::{monitor::Source, platform::bluez::Bluez, signal::Reference};
use rune_dbus::{CallContext, DbusDecode, Decoder, EncodedBody, Interface, MethodError};
use std::{
    collections::{BTreeMap, HashMap},
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{Mutex, mpsc},
    thread,
};

const ADAPTER: &str = "/org/bluez/hci0";
const DEVICE: &str = "/org/bluez/hci0/dev_AB_00_00_00_00_10";
const ID: u64 = 0xab00_0000_0010;
const USER_PATH: &str = "/org/freedesktop/login1/user/_1000";
const SESSION_PATH: &str = "/org/freedesktop/login1/session/_32";
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
const DEVICE_IFACE: &str = "org.bluez.Device1";
const MANAGED: &str = "org.freedesktop.DBus.ObjectManager";

struct Bus {
    daemon: Child,
    address: String,
}

impl Bus {
    fn new() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args([
                "--session",
                "--nofork",
                "--nopidfile",
                "--print-address=1",
                "--address=unix:tmpdir=/tmp",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .expect("install dbus-daemon for the private Linux bus tests");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        assert!(address.starts_with("unix:"));
        Self { daemon, address }
    }

    fn client(&self) -> Connection {
        Connection::connect_address(self.address.trim(), TIMEOUT).unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

#[derive(Default)]
struct State {
    locks: u32,
    active: bool,
    hint: bool,
    remote: bool,
    start: Option<String>,
    filter: bool,
    stopped: bool,
    /// Started by the systemd user manager, like every app in a GNOME menu.
    detached: bool,
    /// This method answers just after the client stopped waiting.
    slow: &'static str,
}

struct Mock(&'static str, Arc<Mutex<State>>);

fn devices() -> BTreeMap<ObjectPath, HashMap<String, VarDict>> {
    let device = |kind: &str, paired: bool, address: &str| {
        HashMap::from([(
            DEVICE_IFACE.into(),
            VarDict::from([
                ("Address".into(), Value::Str(address.into())),
                ("AddressType".into(), Value::Str(kind.into())),
                (
                    "Adapter".into(),
                    Value::ObjectPath(ObjectPath::from_static(ADAPTER)),
                ),
                ("Alias".into(), Value::Str("Relógio".into())),
                ("Paired".into(), Value::Bool(paired)),
                ("RSSI".into(), Value::I16(-49)),
            ]),
        )])
    };
    BTreeMap::from([
        (
            ObjectPath::from_static(ADAPTER),
            HashMap::from([(
                ADAPTER_IFACE.into(),
                VarDict::from([("Powered".into(), Value::Bool(true))]),
            )]),
        ),
        (
            ObjectPath::from_static(DEVICE),
            device("public", true, "AB:00:00:00:00:10"),
        ),
        (
            ObjectPath::from_static("/random"),
            device("random", true, "AB:00:00:00:00:20"),
        ),
        (
            ObjectPath::from_static("/visitor"),
            device("public", false, "AB:00:00:00:00:30"),
        ),
        (
            ObjectPath::from_static("/duplicate"),
            device("public", true, "AB:00:00:00:00:40"),
        ),
        (
            ObjectPath::from_static("/duplicate2"),
            device("public", true, "AB:00:00:00:00:40"),
        ),
    ])
}

fn properties(state: &State) -> VarDict {
    VarDict::from([
        (
            "User".into(),
            Value::Struct(vec![
                Value::U32(uid()),
                Value::ObjectPath(ObjectPath::from_static("/user")),
            ]),
        ),
        ("Id".into(), Value::Str("2".into())),
        ("Active".into(), Value::Bool(true)),
        ("Remote".into(), Value::Bool(state.remote)),
        ("LockedHint".into(), Value::Bool(state.hint)),
        ("Class".into(), Value::Str("user".into())),
        ("Type".into(), Value::Str("wayland".into())),
    ])
}

impl Interface for Mock {
    fn name(&self) -> &'static str {
        self.0
    }

    fn call(
        &self,
        context: &CallContext<'_>,
        member: &str,
        args: &mut Decoder<'_>,
    ) -> Result<EncodedBody, MethodError> {
        let mut state = self.1.lock().unwrap();
        if state.slow == member {
            let locking = member == "Lock";
            if locking {
                state.locks += 1;
                state.hint = true;
            }
            drop(state);
            thread::sleep(TIMEOUT + Duration::from_millis(100));
            state = self.1.lock().unwrap();
            if locking {
                state.active = true;
                return Ok(EncodedBody::encode(&())?);
            }
        }
        match (self.0, member) {
            (MANAGED, "GetManagedObjects") => return Ok(EncodedBody::encode(&(devices(),))?),
            (ADAPTER_IFACE, "SetDiscoveryFilter") => {
                let filter = VarDict::decode(args)?;
                state.filter = filter["Transport"].as_str() == Some("le")
                    && filter["DuplicateData"].as_bool() == Some(true);
            }
            (ADAPTER_IFACE, "StartDiscovery") => state.start = context.sender().map(str::to_string),
            (ADAPTER_IFACE, "StopDiscovery") => {
                state.stopped = state.start.as_deref() == context.sender()
            }
            (MANAGER, "GetUser") if args.read_u32()? == uid() => {
                return Ok(EncodedBody::encode(&(ObjectPath::from_static(USER_PATH),))?);
            }
            (MANAGER, "GetSessionByPID")
                if !state.detached && args.read_u32()? == std::process::id() =>
            {
                return Ok(EncodedBody::encode(&(ObjectPath::from_static(
                    SESSION_PATH,
                ),))?);
            }
            (GNOME | KDE, "Lock") => state.locks += 1,
            (GNOME | KDE, "GetActive") => return Ok(EncodedBody::encode(&(state.active,))?),
            _ => return Err(MethodError::unknown_method(member)),
        }
        Ok(EncodedBody::encode(&())?)
    }

    fn get_property(&self, key: &str) -> Option<Result<Value, MethodError>> {
        match key {
            "Powered" | "Discovering" => Some(Ok(Value::Bool(true))),
            "Display" => Some(Ok(Value::Struct(vec![
                Value::Str("2".into()),
                Value::ObjectPath(ObjectPath::from_static(SESSION_PATH)),
            ]))),
            _ => None,
        }
    }

    fn get_all_properties(&self, out: &mut VarDict) {
        if self.0 == SESSION {
            *out = properties(&self.1.lock().unwrap());
        }
    }
}

struct Services {
    state: Arc<Mutex<State>>,
    server: Connection,
    stop: mpsc::Sender<()>,
    pump: Option<thread::JoinHandle<()>>,
}

impl Services {
    fn start(bus: &Bus) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let server = bus.client();
        for name in [LOGIN, GNOME, KDE, "org.bluez"] {
            assert_eq!(server.request_name(name, 0, TIMEOUT).unwrap(), 1);
        }
        for (path, iface) in [
            (ROOT, MANAGER),
            (SESSION_PATH, SESSION),
            (USER_PATH, USER),
            ("/org/gnome/ScreenSaver", GNOME),
            ("/ScreenSaver", KDE),
            ("/", MANAGED),
            (ADAPTER, ADAPTER_IFACE),
        ] {
            server.serve_at(path, Mock(iface, state.clone()));
        }
        let service = server.clone();
        let (stop, rx) = mpsc::channel();
        let pump = thread::spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_millis(2))
            {
                service.pump_incoming().unwrap();
            }
        });
        Self {
            state,
            server,
            stop,
            pump: Some(pump),
        }
    }

    fn session(&self, bus: &Bus, name: &str) -> Desktop {
        let login = Login::connect(bus.client(), Some("2")).unwrap();
        let saver = Saver::connect(bus.client(), desktop(name).unwrap()).unwrap();
        Desktop {
            local: Ok(Local::new(login, saver)),
            queue: Arc::new(QueueState::new()),
        }
    }

    fn emit(&self, path: &str, interface: &str, key: &str, value: Value) {
        self.server
            .emit_properties_changed(path, interface, VarDict::from([(key.into(), value)]), &[])
            .unwrap();
        // A daemon reply is a barrier after the emitted frame, without a timing assumption.
        self.server.name_has_owner("org.bluez", TIMEOUT).unwrap();
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        self.pump.take().unwrap().join().unwrap();
    }
}

#[test]
fn bluez_uses_fresh_signals_and_owns_only_its_discovery_session() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    let (mut source, catalog) = Bluez::start(bus.client()).unwrap();
    assert_eq!(catalog.len(), 1);
    assert_eq!(catalog[0].id, ID);
    assert!(services.state.lock().unwrap().filter);
    assert!(source.poll().unwrap().is_empty(), "cached RSSI");
    services.emit(DEVICE, DEVICE_IFACE, "RSSI", Value::I16(-61));
    let readings = source.poll().unwrap();
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].device, Reference::Native(ID));
    assert_eq!(readings[0].dbm, -61);
    assert!(source.poll().unwrap().is_empty());
    services.emit(DEVICE, DEVICE_IFACE, "RSSI", Value::I16(127));
    assert!(source.poll().unwrap().is_empty(), "no measurement");
    services.emit(DEVICE, DEVICE_IFACE, "Paired", Value::Bool(false));
    assert_eq!(source.poll().unwrap_err(), Failure::Identity);
    drop(source);
    assert!(services.state.lock().unwrap().stopped);
}

#[test]
fn bluez_ignores_a_crowd_of_other_advertisers() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    let (mut source, _) = Bluez::start(bus.client()).unwrap();
    for i in 0..600 {
        let other = format!("/org/bluez/hci0/dev_{i}");
        services.emit(&other, DEVICE_IFACE, "RSSI", Value::I16(-40));
    }
    services.emit(DEVICE, DEVICE_IFACE, "RSSI", Value::I16(-61));
    let readings = source.poll().unwrap();
    assert_eq!(readings.len(), 1);
    assert_eq!(readings[0].dbm, -61);
}

#[test]
fn bluez_disconnect_and_radio_off_are_faults() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    let (mut source, _) = Bluez::start(bus.client()).unwrap();
    services.emit(ADAPTER, ADAPTER_IFACE, "Powered", Value::Bool(false));
    assert_eq!(source.poll().unwrap_err(), Failure::Radio);
    drop(source);
    let (mut source, _) = Bluez::start(bus.client()).unwrap();
    services.server.release_name("org.bluez", TIMEOUT).unwrap();
    assert_eq!(source.poll().unwrap_err(), Failure::Radio);
}

#[test]
fn both_lockers_require_two_confirmations_and_reject_remote_sessions() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    for name in ["ubuntu:GNOME", "KDE"] {
        *services.state.lock().unwrap() = State::default();
        let mut desktop = services.session(&bus, name);
        desktop.request_lock().unwrap();
        assert_eq!(services.state.lock().unwrap().locks, 1);
        assert!(desktop.notices(true).is_empty());
        services.state.lock().unwrap().active = true;
        assert!(desktop.notices(true).is_empty());
        services.state.lock().unwrap().hint = true;
        assert!(matches!(&*desktop.notices(true), [Notice::Locked]));
        assert!(desktop.notices(true).is_empty());
        assert_eq!(desktop.request_lock(), Err(LockError::Denied));
        services.state.lock().unwrap().hint = false;
        services.state.lock().unwrap().active = false;
        services.emit(SESSION_PATH, SESSION, "LockedHint", Value::Bool(false));
        assert!(matches!(&*desktop.notices(false), [Notice::Unlocked]));
        services.state.lock().unwrap().remote = true;
        assert_eq!(desktop.request_lock(), Err(LockError::Denied));
        assert_eq!(services.state.lock().unwrap().locks, 1);
    }
}

#[test]
fn an_app_outside_the_session_scope_finds_the_users_graphical_session() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    services.state.lock().unwrap().detached = true;
    // An ID left behind in the user manager by an earlier login must not matter.
    for id in [None, Some("stale")] {
        let login = Login::connect(bus.client(), id).unwrap();
        assert_eq!(login.path.as_str(), SESSION_PATH);
    }
    services.state.lock().unwrap().remote = true;
    assert!(matches!(
        Login::connect(bus.client(), None),
        Err(Limitation::Logind)
    ));
}

#[test]
fn a_reply_slower_than_the_timeout_still_waits_for_confirmation() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    let mut desktop = services.session(&bus, "GNOME");
    services.state.lock().unwrap().slow = "Lock";
    // The reply is lost, yet the peer finishes locking just after the timeout.
    desktop.request_lock().unwrap();
    assert!(matches!(&*desktop.notices(true), [Notice::Locked]));
    assert_eq!(services.state.lock().unwrap().locks, 1);
}

#[test]
fn a_silent_locker_is_tolerated_for_a_while_and_can_still_be_locked() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    let mut desktop = services.session(&bus, "GNOME");
    services.state.lock().unwrap().slow = "GetActive";
    fn recheck(desktop: &mut Desktop, silence: Duration) -> Vec<Notice> {
        let Ok(local) = &mut desktop.local else {
            unreachable!()
        };
        local.checked = Duration::ZERO;
        local.silent = local.silent.map(|_| BootClock.now() - silence);
        desktop.notices(false)
    }
    assert!(recheck(&mut desktop, Duration::ZERO).is_empty());
    assert!(recheck(&mut desktop, PATIENCE / 2).is_empty());
    desktop.request_lock().unwrap();
    assert!(desktop.notices(true).is_empty());
    assert!(matches!(
        &*recheck(&mut desktop, PATIENCE),
        [Notice::Failed(Failure::Session)]
    ));
    let mut state = services.state.lock().unwrap();
    (state.slow, state.hint, state.active) = ("", true, true);
    drop(state);
    assert!(matches!(&*desktop.notices(true), [Notice::Locked]));
}

#[test]
fn silence_between_two_answers_is_not_a_disagreement() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    let mut desktop = services.session(&bus, "GNOME");
    // The user locks by hand. GNOME sets the hint first and freezes while it draws.
    services.state.lock().unwrap().hint = true;
    services.emit(SESSION_PATH, SESSION, "LockedHint", Value::Bool(true));
    assert!(desktop.notices(false).is_empty());
    let Ok(local) = &mut desktop.local else {
        unreachable!()
    };
    local.mismatch = local.mismatch.map(|at| at - Duration::from_secs(3));
    assert!(local.mismatch.is_some());
    services.state.lock().unwrap().slow = "GetActive";
    assert!(desktop.notices(false).is_empty());
    services.state.lock().unwrap().slow = "";
    services.emit(SESSION_PATH, SESSION, "IdleHint", Value::Bool(true));
    assert!(desktop.notices(false).is_empty());
    services.state.lock().unwrap().active = true;
    assert!(matches!(&*desktop.notices(false), [Notice::Locked]));
}

#[test]
fn a_blank_screen_is_not_a_lock_and_can_still_be_locked() {
    let bus = Bus::new();
    let services = Services::start(&bus);
    let mut desktop = services.session(&bus, "GNOME");
    services.state.lock().unwrap().active = true;
    services.emit(SESSION_PATH, SESSION, "IdleHint", Value::Bool(true));
    for _ in 0..3 {
        assert!(desktop.notices(false).is_empty());
        let Ok(local) = &mut desktop.local else {
            unreachable!()
        };
        assert!(local.mismatch.is_none());
        local.checked = Duration::ZERO;
    }
    services.emit(SESSION_PATH, SESSION, "IdleHint", Value::Bool(false));
    desktop.request_lock().unwrap();
    services.state.lock().unwrap().hint = true;
    assert!(matches!(&*desktop.notices(true), [Notice::Locked]));
}

#[test]
fn deny_unknown_remote_or_mismatched_sessions_and_owner_loss() {
    assert!(matches!(desktop("sway"), Err(Limitation::Desktop)));
    let mut p = properties(&State::default());
    p.insert("Type".into(), Value::Str("x11".into()));
    assert_eq!(locked(&p, None), Ok(false));
    assert_eq!(locked(&p, Some("wrong")), Err(Limitation::Logind));
    for key in ["Active", "Type", "Class", "User", "Remote", "LockedHint"] {
        let mut p = p.clone();
        p.remove(key);
        assert_eq!(locked(&p, None), Err(Limitation::Logind));
    }
    let bus = Bus::new();
    let services = Services::start(&bus);
    let mut session = services.session(&bus, "GNOME");
    services.server.release_name(GNOME, TIMEOUT).unwrap();
    assert!(matches!(
        &*session.notices(false),
        [Notice::Failed(Failure::Session)]
    ));
}
