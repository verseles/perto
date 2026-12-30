//! Started only by an explicit request from the interactive Windows UI.
//! The worker owns all WinRT and Win32 resources and keeps ticking while minimized.
mod ble;
mod session;

use crate::{
    clock::BootClock,
    monitor::{Command, Mode, Monitor, Snapshot},
    rules::Rules,
    session::Failure,
};
use ::windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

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

pub struct Worker {
    running: Arc<AtomicBool>,
    sender: Sender<Command>,
}

impl Worker {
    pub fn start(
        rules: Rules,
        mut notify: impl FnMut(Snapshot) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));
        let active = running.clone();
        thread::Builder::new()
            .name("perto-ble".into())
            .spawn(move || {
                if let Err(error) = run(rules, receiver, &active, &mut notify)
                    && active.load(Ordering::Acquire)
                {
                    let mut snapshot = Snapshot::new(rules);
                    snapshot.mode = Mode::Unavailable(error);
                    snapshot.message = error.message();
                    notify(snapshot);
                }
            })?;
        Ok(Self { running, sender })
    }

    pub fn send(&self, command: Command) -> bool {
        self.sender.send(command).is_ok()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
    }
}

fn run(
    rules: Rules,
    commands: Receiver<Command>,
    active: &Arc<AtomicBool>,
    notify: &mut impl FnMut(Snapshot),
) -> Result<(), Failure> {
    let _apartment = Apartment::enter()?;
    let (radio, catalog) = ble::Bluetooth::start()?;
    let window = session::Notifications::register()?;
    let mut monitor = Monitor::new(
        BootClock,
        radio,
        session::Workstation(active.clone()),
        catalog,
        rules,
    );
    let mut previous = None;
    while active.load(Ordering::Acquire) {
        let first = match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        for notice in window.drain() {
            monitor.notice(notice);
        }
        for command in first.into_iter().chain(commands.try_iter()) {
            monitor.command(command);
        }
        monitor.tick();
        if previous.as_ref() != Some(monitor.status()) {
            let snapshot = monitor.status().clone();
            notify(snapshot.clone());
            if matches!(snapshot.mode, Mode::Unavailable(_)) {
                break;
            }
            previous = Some(snapshot);
        }
    }
    Ok(())
}
