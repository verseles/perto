//! CoreBluetooth can observe and calibrate. There is no user-session lock
//! request/confirmation pair here, so consent cannot enable a real action.
mod catalog;

use crate::{
    clock::Clock,
    monitor::{Device, Source},
    session::{Failure, Limitation, LockError, Session},
    signal::{FRESH, Reading},
    worker::Driver,
};
use catalog::{Catalog, EMPTY, Packet};
use std::{ffi::c_void, ptr::NonNull, time::Duration};

unsafe extern "C" {
    fn perto_clock_ns() -> u64;
    fn perto_observer_start() -> *const c_void;
    fn perto_observer_drain(token: *const c_void, out: *mut Packet, capacity: usize) -> i32;
    fn perto_observer_stop(token: *const c_void);
}

struct Continuous;

impl Clock for Continuous {
    fn now(&self) -> Duration {
        // SAFETY: no arguments. mach_continuous_time includes sleep.
        Duration::from_nanos(unsafe { perto_clock_ns() })
    }
}

struct CoreBluetooth {
    token: NonNull<c_void>,
    packets: Vec<Packet>,
    catalog: Catalog,
    last: Duration,
}

impl CoreBluetooth {
    fn start() -> Result<Self, Failure> {
        // SAFETY: invoked once on the user-initiated observer thread.
        // A non-null result transfers exactly one retained reference to us.
        let raw = unsafe { perto_observer_start() };
        let token = NonNull::new(raw.cast_mut()).ok_or(Failure::Bundle)?;
        Ok(Self {
            token,
            packets: vec![EMPTY; 512],
            catalog: Catalog::default(),
            last: Continuous.now(),
        })
    }
}

impl Drop for CoreBluetooth {
    fn drop(&mut self) {
        // SAFETY: the observer cannot be cloned. Stop serializes with callbacks
        // and releases the retained token exactly once.
        unsafe { perto_observer_stop(self.token.as_ptr()) }
    }
}

impl Source for CoreBluetooth {
    fn poll(&mut self) -> Result<Vec<Reading>, Failure> {
        let now = Continuous.now();
        if now.is_zero() || now < self.last || now - self.last >= FRESH {
            return Err(Failure::Session);
        }
        self.last = now;
        // SAFETY: the retained token is live, Packet has the bridge's C layout
        // and the bridge checks the slice length before a synchronous copy.
        let n = unsafe {
            perto_observer_drain(
                self.token.as_ptr(),
                self.packets.as_mut_ptr(),
                self.packets.len(),
            )
        };
        match n {
            -1 => Err(Failure::Permission),
            -2 => Err(Failure::Radio),
            n if n >= 0 && n as usize <= self.packets.len() => self.packets[..n as usize]
                .iter()
                .filter_map(|packet| self.catalog.reading(packet).transpose())
                .collect(),
            _ => Err(Failure::Read),
        }
    }

    fn take_discoveries(&mut self) -> Vec<Device> {
        self.catalog.discoveries()
    }
}

struct ObserveOnly;
impl Session for ObserveOnly {
    fn limitation(&self) -> Option<Limitation> {
        Some(Limitation::MacSession)
    }
    fn request_lock(&mut self) -> Result<(), LockError> {
        Err(LockError::Denied)
    }
}

pub(crate) fn run(driver: &mut Driver<'_>) -> Result<(), Failure> {
    driver.drive(Continuous, CoreBluetooth::start()?, ObserveOnly, Vec::new());
    Ok(())
}
