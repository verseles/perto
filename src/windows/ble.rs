//! LE observation only. No pairing, writes or GATT connection. The active scan asks
//! nearby devices for the name they advertise, so the user can find their own.
use crate::{
    clock::{BootClock, Clock},
    monitor::{Device, Source},
    session::Failure,
    signal::{FRESH, RSSI_UNAVAILABLE, Reading, Reference, parse_address},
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
    Storage::Streams::DataReader,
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
const ADDRESS_TYPE: &str = "System.Devices.Aep.Bluetooth.Le.AddressType";

/// Public and random addresses are separate spaces. Keep them apart in one number.
const RANDOM: u64 = 1 << 48;
/// Bound memory even in the presence of rotating addresses.
const CAPACITY: usize = 512;

/// The two top bits of a random address tell a fixed one from one that rotates.
fn rotating(id: u64) -> bool {
    id & RANDOM != 0 && (id >> 46) & 0b11 != 0b11
}

fn read_error(err: Error) -> Failure {
    if err.code().0 as u32 == 0x8007_0005 {
        Failure::Permission
    } else {
        Failure::Read
    }
}

type Catalog = BTreeMap<String, Device>;

fn property(info: &DeviceInformation, key: &str) -> Option<IPropertyValue> {
    info.Properties()
        .and_then(|p| p.Lookup(&key.into()))
        .and_then(|v| v.cast::<IPropertyValue>())
        .ok()
}

fn integer(value: &IPropertyValue) -> Option<i32> {
    value
        .GetInt32()
        .or_else(|_| value.GetUInt8().map(i32::from))
        .ok()
        .or_else(|| value.GetUInt32().ok().and_then(|v| v.try_into().ok()))
}

fn endpoint_id(info: &DeviceInformation) -> Option<u64> {
    let address = property(info, ADDRESS)?.GetString().ok()?;
    let random = property(info, ADDRESS_TYPE).and_then(|v| integer(&v)) == Some(1);
    Some(parse_address(&address.to_string_lossy())? | if random { RANDOM } else { 0 })
}

fn conflicting_endpoint(catalog: &Catalog, id: &str, current: Option<u64>) -> bool {
    match catalog.get(id) {
        Some(known) => current != Some(known.id),
        None => catalog.values().any(|device| Some(device.id) == current),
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
        let Some(address) = endpoint_id(&info) else {
            continue;
        };
        let label = info.Name().map_err(read_error)?.to_string_lossy();
        let id = info.Id().map_err(read_error)?.to_string_lossy();
        catalog.insert(
            id,
            Device {
                paired: true,
                ..Device::from_label(address, &label)
            },
        );
    }
    // Do not offer ambiguous mappings even when two endpoints share a friendly name.
    let mut counts = BTreeMap::new();
    for value in catalog.values() {
        *counts.entry(value.id).or_insert(0) += 1;
    }
    catalog.retain(|_, value| counts[&value.id] == 1);
    Ok(catalog)
}

struct Heard {
    reading: Reading,
    id: u64,
    label: String,
    named: bool,
    rotating: bool,
}

type Incoming = Result<Heard, Failure>;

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

fn maker(company: u16) -> Option<&'static str> {
    Some(match company {
        0x0006 => "Aparelho Microsoft",
        0x004c => "Aparelho Apple",
        0x0075 => "Aparelho Samsung",
        0x0087 => "Aparelho Garmin",
        0x00e0 => "Aparelho Google",
        0x027d => "Aparelho Huawei",
        0x038f => "Aparelho Xiaomi",
        _ => return None,
    })
}

/// Find My accessories set the two top bits of a fixed address but still change it.
fn find_my(packet: &Packet) -> ::windows::core::Result<bool> {
    let makers = packet.Advertisement()?.ManufacturerData()?;
    for index in 0..makers.Size()? {
        let entry = makers.GetAt(index)?;
        if entry.CompanyId()? == 0x004c {
            let data = entry.Data()?;
            return Ok(data.Length()? > 0 && DataReader::FromBuffer(&data)?.ReadByte()? == 0x12);
        }
    }
    Ok(false)
}

/// The advertised name, or the maker while the device has not said its name.
fn label(packet: &Packet) -> ::windows::core::Result<(String, bool)> {
    let data = packet.Advertisement()?;
    let name = data.LocalName()?.to_string_lossy();
    if !name.trim().is_empty() {
        return Ok((name, true));
    }
    let makers = data.ManufacturerData()?;
    for index in 0..makers.Size()? {
        if let Some(text) = maker(makers.GetAt(index)?.CompanyId()?) {
            return Ok((text.into(), false));
        }
    }
    Ok((String::new(), false))
}

/// A wall timestamp only dates the packet. All deadlines use boot time, including sleep.
fn received(packet: &Packet) -> Result<Option<Heard>, Failure> {
    let space = match packet.BluetoothAddressType().map_err(read_error)? {
        BluetoothAddressType::Public => 0,
        BluetoothAddressType::Random => RANDOM,
        _ => return Ok(None),
    };
    let address = packet.BluetoothAddress().map_err(read_error)?;
    if address == 0 || address >= RANDOM {
        return Ok(None);
    }
    let id = address | space;
    let dbm = packet.RawSignalStrengthInDBm().map_err(read_error)?;
    if dbm == RSSI_UNAVAILABLE {
        return Ok(None);
    }
    if !(-127..=20).contains(&dbm) {
        // Any neighbor can send this. It says nothing about the radio.
        return Ok(None);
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
    let (label, named) = label(packet).unwrap_or_default();
    Ok(Some(Heard {
        reading: Reading {
            device: Reference::Native(id),
            at,
            dbm,
        },
        id,
        label,
        named,
        rotating: rotating(id) || space == RANDOM && find_my(packet).unwrap_or(false),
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
        return Ok(parse_address(&address.to_string_lossy()) != Some(device.id & (RANDOM - 1)));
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
    /// Every address seen, and whether its current label is the device's own name.
    /// A paired device keeps the name Windows shows, so it has none here. Windows
    /// also resolves its rotating address: packets arrive with the paired one.
    known: BTreeMap<u64, Option<(String, bool)>>,
    found: Vec<Device>,
    renamed: Vec<Device>,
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
        let props: IIterable<HSTRING> = [ADDRESS, PAIRED, ADDRESS_TYPE]
            .map(HSTRING::from)
            .to_vec()
            .into();
        let catalog = Arc::new(catalog(&selector, &props)?);
        let devices: Vec<Device> = catalog.values().cloned().collect();
        let (tx, rx) = mpsc::sync_channel(4096);
        let overflow = Arc::new(AtomicBool::new(false));
        let queue = Queue {
            tx,
            overflow: overflow.clone(),
        };
        let watcher = Watcher::new().map_err(read_error)?;
        watcher
            .SetScanningMode(BluetoothLEScanningMode::Active)
            .map_err(read_error)?;
        let packets = queue.clone();
        let received = watcher
            .Received(&TypedEventHandler::<Watcher, Packet>::new(
                move |_, args| {
                    if let Some(result) =
                        args.ok().map_err(read_error).and_then(received).transpose()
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
                        Ok(conflicting_endpoint(&catalog, &id, endpoint_id(info)))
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
            known: devices.iter().map(|d| (d.id, None)).collect(),
            found: Vec::new(),
            renamed: Vec::new(),
        };
        ble.endpoints.Start().map_err(read_error)?;
        ble.watcher.Start().map_err(read_error)?;
        Ok((ble, devices))
    }

    fn sort(&mut self, heard: Heard) -> Option<Reading> {
        let Heard {
            reading,
            id,
            label,
            named,
            rotating,
        } = heard;
        let device = || Device {
            rotating,
            ..Device::from_label(id, &label)
        };
        let full = self.known.len() >= CAPACITY;
        match self.known.get_mut(&id) {
            None if full => return None,
            None => {
                self.found.push(device());
                self.known.insert(id, Some((label, named)));
            }
            // A short form of the name must not take turns with the complete one.
            Some(Some((old, own)))
                if !label.is_empty()
                    && (named || !*own)
                    && !(named == *own && old.starts_with(&label)) =>
            {
                self.renamed.push(device());
                (*old, *own) = (label, named);
            }
            Some(_) => {}
        }
        Some(reading)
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
        let heard = self.rx.try_iter().collect::<Result<Vec<_>, _>>()?;
        let mut samples: Vec<_> = heard.into_iter().filter_map(|h| self.sort(h)).collect();
        if self.radio.State().map_err(read_error)? != RadioState::On {
            return Err(Failure::Radio);
        }
        // Both start in the background, and neither goes back to Created.
        if !matches!(
            self.watcher.Status().map_err(read_error)?,
            Status::Created | Status::Started
        ) || !matches!(
            self.endpoints.Status().map_err(read_error)?,
            DeviceWatcherStatus::Created
                | DeviceWatcherStatus::Started
                | DeviceWatcherStatus::EnumerationCompleted
        ) {
            return Err(Failure::Read);
        }
        samples.sort_by_key(|sample| sample.at);
        Ok(samples)
    }

    fn take_discoveries(&mut self) -> Vec<Device> {
        std::mem::take(&mut self.found)
    }

    fn take_names(&mut self) -> Vec<Device> {
        std::mem::take(&mut self.renamed)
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
    fn endpoint_changes_and_new_address_collisions_invalidate_observation() {
        let catalog = Catalog::from([(
            "a".into(),
            Device {
                id: 42,
                name: "Watch".into(),
                ..Device::default()
            },
        )]);
        assert!(!conflicting_endpoint(&catalog, "a", Some(42)));
        assert!(!conflicting_endpoint(&catalog, "b", Some(43)));
        assert!(conflicting_endpoint(&catalog, "b", Some(42)));
        assert!(conflicting_endpoint(&catalog, "a", None));
        assert!(conflicting_endpoint(&catalog, "a", Some(43)));
    }

    #[test]
    fn only_a_resolvable_or_private_random_address_rotates() {
        assert!(!rotating(0x4abb_ccdd_eeff));
        assert!(!rotating(RANDOM | 0xc0bb_ccdd_eeff));
        assert!(rotating(RANDOM | 0x4abb_ccdd_eeff));
        assert!(rotating(RANDOM | 0x0abb_ccdd_eeff));
    }
}
