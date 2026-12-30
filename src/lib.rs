pub mod activity;
#[cfg(all(test, not(target_os = "macos")))]
#[path = "macos/catalog.rs"]
mod apple_catalog;
pub mod clock;
pub mod monitor;
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod platform;
pub mod policy;
pub mod preferences;
pub mod rules;
pub mod session;
pub mod signal;
pub mod simulator;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub mod worker;
