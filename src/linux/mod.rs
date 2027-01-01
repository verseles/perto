//! One unprivileged client of BlueZ, logind and the current desktop's screen locker.
mod bluez;
mod session;

use crate::{clock::Clock, session::Failure, worker::Driver};
use rune_dbus::{Connection, MatchRule, SubscriptionId};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(750);
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";

/// Use the kernel's suspend-inclusive monotonic clock for signal age and all decisions.
#[derive(Clone, Copy)]
struct BootClock;

impl Clock for BootClock {
    fn now(&self) -> Duration {
        let mut t = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: a valid writable timespec. A failed read rolls back to zero,
        // invalidating monitoring rather than extending a deadline.
        if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) } == 0 {
            Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
        } else {
            Duration::ZERO
        }
    }
}

fn owner(bus: &Connection, name: &str) -> rune_dbus::Result<String> {
    bus.call(
        Some(BUS),
        BUS_PATH,
        Some(BUS),
        "GetNameOwner",
        &(name,),
        TIMEOUT,
    )
}

fn watch_owner(bus: &Connection, name: &str) -> rune_dbus::Result<SubscriptionId> {
    bus.subscribe(
        MatchRule::signal()
            .sender(BUS)
            .interface(BUS)
            .member("NameOwnerChanged")
            .arg(0, name),
        TIMEOUT,
    )
}

pub(crate) fn run(driver: &mut Driver<'_>) -> Result<(), Failure> {
    let bus = Connection::system_timeout(TIMEOUT).map_err(|_| Failure::Radio)?;
    // Starting the locker's bus service can take seconds. Do it before the radio,
    // whose polls must never be that far apart.
    let session = session::Desktop::open(driver.active.clone());
    let (source, devices) = bluez::Bluez::start(bus)?;
    driver.drive(BootClock, source, session, devices);
    Ok(())
}
