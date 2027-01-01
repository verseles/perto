//! Own WinRT and WTS on the observer thread.
mod ble;
mod session;

use crate::{clock::BootClock, session::Failure, worker::Driver};
use ::windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
struct Apartment;

impl Apartment {
    fn enter() -> Result<Self, Failure> {
        // SAFETY: this dedicated worker has no existing COM apartment.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| Failure::Read)?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: paired with a successful RoInitialize on this thread.
        unsafe { RoUninitialize() }
    }
}

pub(crate) fn run(driver: &mut Driver<'_>) -> Result<(), Failure> {
    let _apartment = Apartment::enter()?;
    let (radio, catalog) = ble::Bluetooth::start()?;
    let workstation =
        session::Workstation(driver.active.clone(), session::Notifications::register()?);
    driver.drive(BootClock, radio, workstation, catalog);
    Ok(())
}
