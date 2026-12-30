//! Never reduce an Apple UUID to a Bluetooth address or treat a name as identity.
use crate::{
    monitor::Device,
    session::Failure,
    signal::{Reading, Reference},
};
use std::{collections::HashMap, time::Duration};

#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct Packet {
    pub at_ns: u64,
    pub identifier: [u8; 16],
    pub dbm: i16,
    pub label: [u8; 96],
}

pub(super) const EMPTY: Packet = Packet {
    at_ns: 0,
    identifier: [0; 16],
    dbm: 0,
    label: [0; 96],
};

#[derive(Default)]
pub(super) struct Catalog {
    ids: HashMap<[u8; 16], u64>,
    new: Vec<Device>,
}

impl Catalog {
    pub(super) fn reading(&mut self, packet: &Packet) -> Result<Reading, Failure> {
        if packet.identifier == [0; 16] || packet.at_ns == 0 {
            return Err(Failure::Identity);
        }
        let id = match self.ids.get(&packet.identifier) {
            Some(&id) => id,
            None => {
                // Bound memory even in the presence of rotating identifiers.
                // Never recycle a handle within an observation.
                if self.ids.len() >= 512 {
                    return Err(Failure::Identity);
                }
                let id = self.ids.len() as u64 + 1;
                let end = packet
                    .label
                    .iter()
                    .position(|b| *b == 0)
                    .unwrap_or(packet.label.len());
                let name: String = String::from_utf8_lossy(&packet.label[..end])
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect();
                let name = if name.trim().is_empty() {
                    "Aparelho BLE".to_string()
                } else {
                    name
                };
                self.ids.insert(packet.identifier, id);
                self.new.push(Device { id, name });
                id
            }
        };
        Ok(Reading {
            device: Reference::Native(id),
            at: Duration::from_nanos(packet.at_ns),
            dbm: packet.dbm,
        })
    }

    pub(super) fn discoveries(&mut self) -> Vec<Device> {
        std::mem::take(&mut self.new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_names_and_matching_uuid_prefixes_never_merge() {
        let mut catalog = Catalog::default();
        let mut a = Packet {
            at_ns: 123,
            identifier: [1; 16],
            dbm: -45,
            ..EMPTY
        };
        a.label[..6].copy_from_slice(b"Watch\n");
        let mut b = a;
        b.identifier[15] = 2;
        let first = catalog.reading(&a).unwrap();
        let second = catalog.reading(&b).unwrap();
        assert_ne!(first.device, second.device);
        let list = catalog.discoveries();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Watch");
        a.label[0] = b'X';
        assert_eq!(catalog.reading(&a).unwrap().device, first.device);
        assert!(catalog.discoveries().is_empty());
        assert_eq!(catalog.reading(&EMPTY).unwrap_err(), Failure::Identity);
        assert_eq!(std::mem::size_of::<Packet>(), 128);
    }
}
