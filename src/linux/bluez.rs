//! Read paired public endpoints. Never pair, connect, power on an adapter or modify a device.
use super::{BootClock, PROPERTIES, TIMEOUT, owner, watch_owner};
use crate::{
    clock::Clock,
    monitor::{Device, Source},
    session::Failure,
    signal::{FRESH, RSSI_UNAVAILABLE, Reading, Reference, parse_address},
};
use rune_dbus::{Connection, MatchRule, Message, ObjectPath, SubscriptionId, Value, VarDict};
use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

const BLUEZ: &str = "org.bluez";
const OBJECTS: &str = "org.freedesktop.DBus.ObjectManager";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
type Interfaces = HashMap<String, VarDict>;
type Objects = BTreeMap<ObjectPath, Interfaces>;
type Catalog = BTreeMap<String, Device>;

fn failure(error: rune_dbus::Error) -> Failure {
    match error.error_name() {
        Some(
            "org.bluez.Error.NotAuthorized"
            | "org.bluez.Error.NotPermitted"
            | "org.freedesktop.DBus.Error.AccessDenied",
        ) => Failure::Permission,
        Some(
            "org.bluez.Error.NotReady"
            | "org.bluez.Error.NotSupported"
            | "org.freedesktop.DBus.Error.NameHasNoOwner",
        ) => Failure::Radio,
        _ => Failure::Read,
    }
}

fn id(props: &VarDict) -> Option<u64> {
    parse_address(props.get("Address")?.as_str()?)
}

fn on_adapter(props: &VarDict, adapter: &str) -> bool {
    props
        .get("Adapter")
        .and_then(Value::as_object_path)
        .is_some_and(|path| path.as_str() == adapter)
}

fn catalog(objects: &Objects, adapter: &str) -> Catalog {
    let mut candidates = Catalog::new();
    let mut counts = HashMap::<u64, usize>::new();
    for (path, object) in objects {
        let Some(props) = object.get(DEVICE).filter(|d| on_adapter(d, adapter)) else {
            continue;
        };
        let Some(address) = id(props) else { continue };
        *counts.entry(address).or_default() += 1;
        if props.get("AddressType").and_then(Value::as_str) != Some("public")
            || props.get("Paired").and_then(Value::as_bool) != Some(true)
        {
            continue;
        }
        let label = props
            .get("Alias")
            .or_else(|| props.get("Name"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        candidates.insert(
            path.as_str().into(),
            Device {
                paired: true,
                ..Device::from_label(address, label)
            },
        );
    }
    candidates.retain(|_, d| counts[&d.id] == 1);
    candidates
}

fn select(objects: &Objects) -> Result<(String, Catalog), Failure> {
    let (adapter, devices) = objects
        .iter()
        .filter(|(_, interfaces)| {
            interfaces
                .get(ADAPTER)
                .and_then(|p| p.get("Powered"))
                .and_then(Value::as_bool)
                == Some(true)
        })
        .map(|(path, _)| (path.as_str().to_string(), catalog(objects, path.as_str())))
        .max_by_key(|(_, devices)| devices.len())
        .ok_or(Failure::Radio)?;
    if devices.is_empty() {
        return Err(Failure::NoReference);
    }
    Ok((adapter, devices))
}

pub(super) struct Bluez {
    bus: Connection,
    peer: String,
    adapter: String,
    catalog: Catalog,
    signals: Vec<SubscriptionId>,
    changed: SubscriptionId,
    last_poll: Duration,
    verified: Duration,
}

impl Bluez {
    pub(super) fn start(bus: Connection) -> Result<(Self, Vec<Device>), Failure> {
        let changed = watch_owner(&bus, BLUEZ).map_err(failure)?;
        let peer = owner(&bus, BLUEZ).map_err(failure)?;
        let signal = || MatchRule::signal().sender(&peer);
        let mut signals = vec![
            bus.subscribe(signal().interface(OBJECTS), TIMEOUT)
                .map_err(failure)?,
        ];
        let objects: Objects = bus
            .call(
                Some(&peer),
                "/",
                Some(OBJECTS),
                "GetManagedObjects",
                &(),
                TIMEOUT,
            )
            .map_err(failure)?;
        let (adapter, catalog) = select(&objects)?;
        let devices = catalog.values().cloned().collect();
        // BlueZ reports every advertiser nearby. Leave the others on the bus, or a
        // crowded place fills the queue and stops the monitor.
        for path in catalog.keys().chain([&adapter]) {
            let rule = signal()
                .interface(PROPERTIES)
                .member("PropertiesChanged")
                .path(path.as_str());
            signals.push(bus.subscribe(rule, TIMEOUT).map_err(failure)?);
        }
        let filter = VarDict::from([
            ("Transport".into(), Value::Str("le".into())),
            ("DuplicateData".into(), Value::Bool(true)),
        ]);
        bus.call::<_, ()>(
            Some(&peer),
            &adapter,
            Some(ADAPTER),
            "SetDiscoveryFilter",
            &(filter,),
            TIMEOUT,
        )
        .map_err(failure)?;
        bus.call::<_, ()>(
            Some(&peer),
            &adapter,
            Some(ADAPTER),
            "StartDiscovery",
            &(),
            TIMEOUT,
        )
        .map_err(failure)?;
        let now = BootClock.now();
        let mut source = Self {
            bus,
            peer,
            adapter,
            catalog,
            signals,
            changed,
            last_poll: now,
            verified: now,
        };
        // Drain setup races, but never treat cached RSSI or a pre-start packet as fresh.
        source.poll()?;
        Ok((source, devices))
    }

    fn properties(&self, path: &str, msg: &Message) -> Result<Option<Reading>, Failure> {
        let (interface, props, invalid): (String, VarDict, Vec<String>) =
            msg.decode_body().map_err(failure)?;
        let invalidated = |key: &str| invalid.iter().any(|k| k == key);
        if path == self.adapter && interface == ADAPTER {
            for key in ["Powered", "Discovering"] {
                if invalidated(key) || props.get(key).is_some_and(|v| v.as_bool() != Some(true)) {
                    return Err(Failure::Radio);
                }
            }
        }
        if interface != DEVICE {
            return Ok(None);
        }
        let Some(device) = self.catalog.get(path) else {
            return Ok(None);
        };
        if ["Address", "AddressType", "Paired", "Adapter"]
            .into_iter()
            .any(invalidated)
            || props.contains_key("Address") && id(&props) != Some(device.id)
            || props
                .get("Paired")
                .is_some_and(|p| p.as_bool() != Some(true))
            || props
                .get("AddressType")
                .is_some_and(|a| a.as_str() != Some("public"))
            || props.contains_key("Adapter") && !on_adapter(&props, &self.adapter)
        {
            return Err(Failure::Identity);
        }
        let Some(rssi) = props.get("RSSI") else {
            return Ok(None);
        };
        let dbm = rssi.as_i16().ok_or(Failure::Read)?;
        if dbm == RSSI_UNAVAILABLE {
            return Ok(None);
        }
        if !(-127..=20).contains(&dbm) {
            return Err(Failure::Read);
        }
        Ok(Some(Reading {
            device: Reference::Native(device.id),
            at: BootClock.now(),
            dbm,
        }))
    }

    fn event(&self, msg: &Message) -> Result<Option<Reading>, Failure> {
        match (
            msg.header.interface.as_deref(),
            msg.header.member.as_deref(),
        ) {
            (Some(PROPERTIES), Some("PropertiesChanged")) => {
                let path = msg.header.path.as_ref().ok_or(Failure::Read)?;
                return self.properties(path.as_str(), msg);
            }
            (Some(OBJECTS), Some("InterfacesRemoved")) => {
                let (path, removed): (ObjectPath, Vec<String>) =
                    msg.decode_body().map_err(failure)?;
                if path.as_str() == self.adapter && removed.iter().any(|i| i == ADAPTER) {
                    return Err(Failure::Radio);
                }
                if self.catalog.contains_key(path.as_str()) && removed.iter().any(|i| i == DEVICE) {
                    return Err(Failure::Identity);
                }
            }
            (Some(OBJECTS), Some("InterfacesAdded")) => {
                let (path, added): (ObjectPath, Interfaces) = msg.decode_body().map_err(failure)?;
                if let Some(props) = added.get(DEVICE)
                    && (self.catalog.contains_key(path.as_str())
                        || (on_adapter(props, &self.adapter)
                            && self.catalog.values().any(|d| Some(d.id) == id(props))))
                {
                    return Err(Failure::Identity);
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

impl Source for Bluez {
    fn poll(&mut self) -> Result<Vec<Reading>, Failure> {
        let now = BootClock.now();
        if now < self.last_poll || now - self.last_poll >= FRESH {
            return Err(Failure::Session);
        }
        self.last_poll = now;
        // Watch health even during radio silence. A vanishing BlueZ or adapter
        // must never be interpreted as a device leaving the desk.
        if now.saturating_sub(self.verified) >= Duration::from_secs(1) {
            for key in ["Powered", "Discovering"] {
                if !self
                    .bus
                    .get_property::<bool>(&self.peer, &self.adapter, ADAPTER, key, TIMEOUT)
                    .map_err(failure)?
                {
                    return Err(Failure::Radio);
                }
            }
            self.verified = now;
        }
        self.bus.pump_incoming().map_err(failure)?;
        if self.bus.try_next_signal(self.changed).is_some() {
            return Err(Failure::Radio);
        }
        let mut readings = Vec::new();
        let mut received = 0;
        while let Some(message) = self
            .signals
            .iter()
            .find_map(|signal| self.bus.try_next_signal(*signal))
        {
            received += 1;
            if received >= 512 {
                return Err(Failure::Read);
            }
            if let Some(reading) = self.event(&message)? {
                readings.push(reading);
            }
        }
        Ok(readings)
    }
}

impl Drop for Bluez {
    fn drop(&mut self) {
        // Same unprivileged client. Other clients retain their discovery sessions.
        let _ = self.bus.call::<_, ()>(
            Some(&self.peer),
            &self.adapter,
            Some(ADAPTER),
            "StopDiscovery",
            &(),
            TIMEOUT,
        );
    }
}
