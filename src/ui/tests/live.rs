//! Real callbacks and monitor loop with a virtual BLE source and a counting lock adapter.
use super::*;
use perto::{
    clock::Clock,
    monitor::{Command, Device, Monitor, Notice, Source},
    rules::Rules,
    session::{Failure, LockError, Session},
    signal::{Reading, Reference},
};
use std::{cell::Cell, rc::Rc, sync::mpsc, time::Duration};

#[derive(Clone, Default)]
struct Desk {
    now: Rc<Cell<u64>>,
    strength: Rc<Cell<i16>>,
    locks: Rc<Cell<u32>>,
}

impl Clock for Desk {
    fn now(&self) -> Duration {
        Duration::from_secs(self.now.get())
    }
}

impl Source for Desk {
    fn poll(&mut self) -> Result<Vec<Reading>, Failure> {
        Ok(vec![Reading {
            device: Reference::Native(42),
            at: self.now(),
            dbm: self.strength.get(),
        }])
    }
}

impl Session for Desk {
    fn request_lock(&mut self) -> Result<(), LockError> {
        self.locks.set(self.locks.get() + 1);
        Ok(())
    }
}

struct Rig {
    ui: Ui,
    desk: Desk,
    live: Monitor<Desk, Desk, Desk>,
    commands: mpsc::Receiver<Command>,
}

impl Rig {
    fn tick(&mut self, dbm: i16, n: u64) {
        for command in self.commands.try_iter() {
            self.live.command(command);
        }
        for _ in 0..n {
            self.desk.now.set(self.desk.now.get() + 1);
            self.desk.strength.set(dbm);
            self.live.tick();
        }
        self.ui
            .update(|s, _| assert!(s.accept_snapshot(0, self.live.status().clone())));
        self.ui.frame(1. / 60.);
    }

    fn activate(&mut self, id: &'static str) {
        self.ui.update(|_, tx| tx.focus_and_reveal(id, true));
        for _ in 0..30 {
            self.ui.frame(1. / 60.);
        }
        click(&mut self.ui, id);
    }
}

#[test]
fn consent_preview_and_late_monitor_updates_through_the_real_window() {
    let desk = Desk::default();
    let (sender, commands) = mpsc::channel();
    let mut rig = Rig {
        ui: runtime(SIZE, false),
        live: Monitor::new(
            desk.clone(),
            desk.clone(),
            desk.clone(),
            vec![Device {
                id: 42,
                name: "Relógio".into(),
                ..Device::default()
            }],
            Rules::default(),
        ),
        desk,
        commands,
    };
    rig.ui
        .update(move |s, _| s.live_send = Some(Box::new(move |c| sender.send(c).is_ok())));
    rig.tick(-45, 4);
    rig.activate("ble-42");
    rig.tick(-45, 1);
    rig.activate("to-calibration");
    rig.activate("measure-desk");
    rig.tick(-45, 7);
    rig.activate("measure-away");
    rig.tick(-89, 7);
    assert_eq!(rig.ui.state.rules().near_dbm, -56);
    assert!(!rig.live.status().ready);
    rig.tick(-45, 8);
    rig.tick(-89, 14);
    rig.tick(-45, 8);
    assert_eq!(rig.desk.locks.get(), 0);
    assert!(rig.live.status().ready);
    rig.activate("nav-home");
    assert!(rig.ui.find("last-preview").is_some());
    rig.activate("calibrate");
    rig.activate("arm");
    rig.tick(-45, 1);
    assert_eq!(rig.live.status().mode, Mode::Armed);
    rig.activate("nav-test");
    for id in ["password", "move", "wait"] {
        click(&mut rig.ui, id);
    }
    assert!(rig.commands.try_recv().is_err());
    assert_eq!(rig.desk.locks.get(), 0);
    rig.tick(-89, 13);
    assert_eq!(rig.desk.locks.get(), 1);
    rig.live.notice(Notice::Locked);
    rig.tick(-45, 10);
    assert_eq!(rig.desk.locks.get(), 1);

    rig.activate("nav-settings");
    rig.activate("section-rules");
    rig.activate("exit-plus");
    rig.activate("exit-plus");
    // The previous snapshot may be in flight while the user is editing.
    rig.ui
        .update(|s, _| assert!(s.accept_snapshot(0, rig.live.status().clone())));
    assert_eq!(rig.ui.state.rules().exit_seconds, 12);
    rig.tick(-45, 1);
    assert_eq!(rig.live.status().rules.exit_seconds, 12);
    assert_eq!(rig.live.status().mode, Mode::Reading);
    rig.activate("section-device");
    rig.activate("simulation");
    assert!(rig.ui.state.live.is_none());
    rig.ui
        .update(|s, _| assert!(!s.accept_snapshot(0, rig.live.status().clone())));
    assert!(rig.ui.state.live.is_none());
}
