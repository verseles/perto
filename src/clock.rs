//! All deadlines are durations on one boot/experiment timeline, never civil time.
use std::time::Duration;

pub trait Clock {
    fn now(&self) -> Duration;
}

#[derive(Default, Debug)]
pub struct VirtualClock(Duration);

impl Clock for VirtualClock {
    fn now(&self) -> Duration {
        self.0
    }
}

impl VirtualClock {
    pub fn advance(&mut self, elapsed: Duration) {
        self.0 = self.0.saturating_add(elapsed);
    }
}

#[cfg(windows)]
pub struct BootClock;

#[cfg(windows)]
impl Clock for BootClock {
    fn now(&self) -> Duration {
        // SAFETY: GetTickCount64 has no arguments and includes sleep and hibernation.
        let ms = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
        Duration::from_millis(ms)
    }
}
