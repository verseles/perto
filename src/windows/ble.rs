//! Passive LE observation only. No pairing, address resolution, writes or GATT connection.
use crate::{
    clock::{BootClock, Clock},
    monitor::{Device, Source},
    session::Failure,
    signal::{FRESH, RSSI_UNAVAILABLE, Reading, Reference},
};
use ::windows::{
    Devices::{
        Bluetooth::{
            Advertisement::{
                BluetoothLEAdvertisementReceivedEventArgs as Packet,
                BluetoothLEAdvertisementWatcher as Watcher,
                BluetoothLEAdvertisementWatcherStatus as Status,
                BluetoothLEAdvertisementWatcherStoppedEventArgs as Stopped,
                BluetoothLEScanningMode,
            },
            BluetoothAdapter, BluetoothAddressType, BluetoothError, BluetoothLEDevice,
        },
        Enumeration::{
            DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
            DeviceWatcherStatus,
        },
        Radios::{Radio, RadioState},
    },
    Foundation::{IPropertyValue, TypedEventHandler},
    core::{Error, HSTRING, Interface},
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_collections::IIterable;

const ADDRESS: &str = "System.Devices.Aep.DeviceAddress";
const PAIRED: &str = "System.Devices.Aep.IsPaired";

fn read_error(err: Error) -> Failure {
    if err.code().0 as u32 == 0x8007_0005 {
        Failure::Permission
    } else {
        Failure::Read
    }
}

fn parse_address(value: &str) -> Option<u64> {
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

type Catalog = BTreeMap<String, Device>;

fn endpoint_address(info: &DeviceInformation) -> Option<u64> {
    let address = info
        .Properties()
        .and_then(|p| p.Lookup(&ADDRESS.into()))
        .and_then(|v| v.cast::<IPropertyValue>())
        .and_then(|v| v.GetString())
        .ok()?;
    parse_address(&address.to_string_lossy())
}

fn conflicting_endpoint(catalog: &Catalog, id: &str, current: Option<u64>) -> bool {
    match catalog.get(id) {
        Some(known) => current != Some(known.address),
        None => catalog
            .values()
            .any(|device| Some(device.address) == current),
    }
}

fn catalog(selector: &HSTRING, props: &IIterable<HSTRING>) -> Result<Catalog, Failure> {
    let devices = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        selector,
        props,
        DeviceInformationKind::AssociationEndpoint,
    )
    .and_then(|op| op.join())
    .map_err(read_error)?;
    let mut catalog = Catalog::new();
    for index in 0..devices.Size().map_err(read_error)? {
        let info = devices.GetAt(index).map_err(read_error)?;
        if !info
            .Pairing()
            .and_then(|p| p.IsPaired())
            .map_err(read_error)?
        {
            continue;
        }
        let Some(address) = endpoint_address(&info) else {
            continue;
        };
        let name: String = info
            .Name()
            .map_err(read_error)?
            .to_string_lossy()
            .chars()
            .filter(|ch| {
                !ch.is_control() && !matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(48)
            .collect();
        let name = if name.trim().is_empty() {
            "Aparelho BLE".into()
        } else {
            name
        };
        let id = info.Id().map_err(read_error)?.to_string_lossy();
        catalog.insert(id, Device { address, name });
    }
    // Do not offer ambiguous mappings even when two endpoints share a friendly name.
    let mut counts = BTreeMap::new();
    for value in catalog.values() {
        *counts.entry(value.address).or_insert(0) += 1;
    }
    catalog.retain(|_, value| counts[&value.address] == 1);
    Ok(catalog)
}

type Incoming = Result<Reading, Failure>;

#[derive(Clone)]
struct Queue {
    tx: SyncSender<Incoming>,
    overflow: Arc<AtomicBool>,
}

impl Queue {
    fn send(&self, event: Incoming) {
        if self.tx.try_send(event).is_err() {
            self.overflow.store(true, Ordering::Release);
        }
    }
}

/// A wall timestamp only dates the packet. All deadlines use boot time, including sleep.
fn received(packet: &Packet, catalog: &Catalog) -> Result<Option<Reading>, Failure> {
    if packet.BluetoothAddressType().map_err(read_error)? != BluetoothAddressType::Public {
        return Ok(None);
    }
    let address = packet.BluetoothAddress().map_err(read_error)?;
    if !catalog.values().any(|d| d.address == address) {
        return Ok(None);
    }
    let dbm = packet.RawSignalStrengthInDBm().map_err(read_error)?;
    if dbm == RSSI_UNAVAILABLE {
        return Ok(None);
    }
    if !(-127..=20).contains(&dbm) {
        return Err(Failure::Read);
    }
    let ticks = packet.Timestamp().map_err(read_error)?.UniversalTime;
    const UNIX_TICKS: i64 = 116_444_736_000_000_000;
    let elapsed_ticks = ticks
        .checked_sub(UNIX_TICKS)
        .and_then(|d| u64::try_from(d).ok())
        .ok_or(Failure::Read)?;
    let measured = Duration::from_micros(elapsed_ticks / 10);
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Failure::Read)?;
    if measured > wall + Duration::from_millis(100) {
        return Err(Failure::Read);
    }
    let age = wall.saturating_sub(measured);
    if age >= FRESH {
        return Ok(None);
    }
    let at = BootClock.now().checked_sub(age).ok_or(Failure::Read)?;
    Ok(Some(Reading {
        device: Reference::PublicAddress(address),
        at,
        dbm,
    }))
}

fn identity_changed(
    update: &DeviceInformationUpdate,
    catalog: &Catalog,
) -> ::windows::core::Result<bool> {
    let Some(device) = catalog.get(&update.Id()?.to_string_lossy()) else {
        return Ok(false);
    };
    let props = update.Properties()?;
    if props.HasKey(&PAIRED.into())?
        && !props
            .Lookup(&PAIRED.into())?
            .cast::<IPropertyValue>()?
            .GetBoolean()?
    {
        return Ok(true);
    }
    if props.HasKey(&ADDRESS.into())? {
        let address = props
            .Lookup(&ADDRESS.into())?
            .cast::<IPropertyValue>()?
            .GetString()?;
        return Ok(parse_address(&address.to_string_lossy()) != Some(device.address));
    }
    Ok(false)
}

pub(super) struct Bluetooth {
    watcher: Watcher,
    radio: Radio,
    endpoints: DeviceWatcher,
    rx: Receiver<Incoming>,
    overflow: Arc<AtomicBool>,
    received: i64,
    stopped: i64,
    removed: i64,
    updated: i64,
    added: i64,
    last_poll: Duration,
}

impl Bluetooth {
    pub fn start() -> Result<(Self, Vec<Device>), Failure> {
        let adapter = BluetoothAdapter::GetDefaultAsync()
            .and_then(|op| op.join())
            .map_err(|err| {
                if read_error(err) == Failure::Permission {
                    Failure::Permission
                } else {
                    Failure::Radio
                }
            })?;
        if !adapter.IsLowEnergySupported().map_err(read_error)? {
            return Err(Failure::Radio);
        }
        let radio = adapter
            .GetRadioAsync()
            .and_then(|op| op.join())
            .map_err(read_error)?;
        if radio.State().map_err(read_error)? != RadioState::On {
            return Err(Failure::Radio);
        }
        let selector =
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).map_err(read_error)?;
        let props: IIterable<HSTRING> = vec![HSTRING::from(ADDRESS), HSTRING::from(PAIRED)].into();
        let catalog = Arc::new(catalog(&selector, &props)?);
        let devices = catalog.values().cloned().collect();
        let (tx, rx) = mpsc::sync_channel(256);
        let overflow = Arc::new(AtomicBool::new(false));
        let queue = Queue {
            tx,
            overflow: overflow.clone(),
        };
        let watcher = Watcher::new().map_err(read_error)?;
        watcher
            .SetScanningMode(BluetoothLEScanningMode::Passive)
            .map_err(read_error)?;
        let packets = queue.clone();
        let known = catalog.clone();
        let received = watcher
            .Received(&TypedEventHandler::<Watcher, Packet>::new(
                move |_, args| {
                    if let Some(result) = args
                        .ok()
                        .map_err(read_error)
                        .and_then(|p| received(p, &known))
                        .transpose()
                    {
                        packets.send(result);
                    }
                    Ok(())
                },
            ))
            .map_err(read_error)?;
        let stopped_queue = queue.clone();
        let stopped = watcher
            .Stopped(&TypedEventHandler::<Watcher, Stopped>::new(
                move |_, args| {
                    let error = match args.ok().and_then(|a| a.Error()) {
                        Ok(
                            BluetoothError::RadioNotAvailable
                            | BluetoothError::DisabledByUser
                            | BluetoothError::NotSupported,
                        ) => Failure::Radio,
                        Ok(BluetoothError::DisabledByPolicy | BluetoothError::ConsentRequired) => {
                            Failure::Permission
                        }
                        _ => Failure::Read,
                    };
                    stopped_queue.send(Err(error));
                    Ok(())
                },
            ))
            .map_err(read_error)?;

        let endpoints = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
            &selector,
            &props,
            DeviceInformationKind::AssociationEndpoint,
        )
        .map_err(read_error)?;
        let removed_queue = queue.clone();
        let known = catalog.clone();
        let removed = endpoints
            .Removed(
                &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(
                    move |_, args| {
                        if args
                            .ok()
                            .and_then(|u| u.Id())
                            .map(|id| known.contains_key(&id.to_string_lossy()))
                            .unwrap_or(true)
                        {
                            removed_queue.send(Err(Failure::Identity));
                        }
                        Ok(())
                    },
                ),
            )
            .map_err(read_error)?;
        let updated_queue = queue.clone();
        let known = catalog.clone();
        let updated = endpoints
            .Updated(
                &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(
                    move |_, args| {
                        if args
                            .ok()
                            .and_then(|u| identity_changed(u, &known))
                            .unwrap_or(true)
                        {
                            updated_queue.send(Err(Failure::Identity));
                        }
                        Ok(())
                    },
                ),
            )
            .map_err(read_error)?;
        // Added also replays existing endpoints. Check for changes between
        // enumeration and subscription, or a second endpoint claiming a known address.
        let added = endpoints
            .Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
                move |_, args| {
                    let conflict = args.ok().and_then(|info| {
                        let id = info.Id()?.to_string_lossy();
                        Ok(conflicting_endpoint(&catalog, &id, endpoint_address(info)))
                    });
                    if conflict.unwrap_or(true) {
                        queue.send(Err(Failure::Identity));
                    }
                    Ok(())
                },
            ))
            .map_err(read_error)?;
        let ble = Self {
            watcher,
            radio,
            endpoints,
            rx,
            overflow,
            received,
            stopped,
            removed,
            updated,
            added,
            last_poll: BootClock.now(),
        };
        ble.endpoints.Start().map_err(read_error)?;
        ble.watcher.Start().map_err(read_error)?;
        Ok((ble, devices))
    }
}

impl Source for Bluetooth {
    fn poll(&mut self) -> Result<Vec<Reading>, Failure> {
        // A frozen process received nothing. That gap says nothing about the device.
        let now = BootClock.now();
        if now < self.last_poll || now - self.last_poll >= FRESH {
            return Err(Failure::Session);
        }
        self.last_poll = now;
        if self.overflow.load(Ordering::Acquire) {
            return Err(Failure::Read);
        }
        let mut samples = self.rx.try_iter().collect::<Result<Vec<_>, _>>()?;
        if self.radio.State().map_err(read_error)? != RadioState::On {
            return Err(Failure::Radio);
        }
        if self.watcher.Status().map_err(read_error)? != Status::Started
            || !matches!(
                self.endpoints.Status().map_err(read_error)?,
                DeviceWatcherStatus::Started | DeviceWatcherStatus::EnumerationCompleted
            )
        {
            return Err(Failure::Read);
        }
        samples.sort_by_key(|sample| sample.at);
        Ok(samples)
    }
}

impl Drop for Bluetooth {
    fn drop(&mut self) {
        let _ = self.watcher.RemoveReceived(self.received);
        let _ = self.watcher.RemoveStopped(self.stopped);
        let _ = self.endpoints.RemoveRemoved(self.removed);
        let _ = self.endpoints.RemoveUpdated(self.updated);
        let _ = self.endpoints.RemoveAdded(self.added);
        let _ = self.endpoints.Stop();
        let _ = self.watcher.Stop();
    }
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

    #[test]
    fn endpoint_changes_and_new_address_collisions_invalidate_observation() {
        let catalog = Catalog::from([(
            "a".into(),
            Device {
                address: 42,
                name: "Watch".into(),
            },
        )]);
        assert!(!conflicting_endpoint(&catalog, "a", Some(42)));
        assert!(!conflicting_endpoint(&catalog, "b", Some(43)));
        assert!(conflicting_endpoint(&catalog, "b", Some(42)));
        assert!(conflicting_endpoint(&catalog, "a", None));
        assert!(conflicting_endpoint(&catalog, "a", Some(43)));
    }
}
