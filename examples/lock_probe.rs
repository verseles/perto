//! Drive the real worker through one departure and one sign-in. This locks the
//! session it runs in, so it refuses to start outside a container.
//! Use `scripts/desktop_session.py`, which also supplies a synthetic radio.
#[cfg(target_os = "linux")]
fn main() {
    use perto::{
        monitor::{Command, Mode, Snapshot},
        policy::Phase,
        rules::Rules,
        signal::Position,
        worker::Worker,
    };
    use std::{
        fs,
        path::Path,
        process::exit,
        sync::mpsc,
        time::{Duration, Instant},
    };

    assert!(
        Path::new("/run/.containerenv").exists(),
        "Run this only in the disposable container"
    );
    let radio = |dbm: i16| fs::write("/tmp/perto-rssi", dbm.to_string()).unwrap();
    // Leave after the runner had time to change the desktop's state.
    let pause = Duration::from_secs(if std::env::args().any(|a| a == "--wait") {
        6
    } else {
        0
    });
    radio(-45);
    let (sender, snapshots) = mpsc::channel::<Snapshot>();
    let rules = Rules {
        exit_seconds: 3,
        return_seconds: 2,
        ..Rules::default()
    };
    let worker = Worker::start(rules, move |s| drop(sender.send(s))).unwrap();
    let start = Instant::now();
    let mut step = 0;
    let mut leave = None;
    while start.elapsed() < Duration::from_secs(60) {
        if leave.is_some_and(|at| Instant::now() >= at) {
            radio(-88);
            leave = None;
        }
        let Ok(s) = snapshots.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        if let Mode::Unavailable(failure) = s.mode {
            println!("FAILED {failure:?} at step {step}");
            exit(1);
        }
        if let Some(limit) = s.limitation {
            println!("LIMITED {limit:?}");
            exit(1);
        }
        match step {
            0 if !s.devices.is_empty() => {
                worker.send(Command::Select(s.devices[0].id));
            }
            1 if s.selected.is_some() => {
                worker.send(Command::Measure(Position::Desk));
            }
            2 if s.calibration.progress().0 == 7 => {
                radio(-88);
                std::thread::sleep(Duration::from_secs(1));
                worker.send(Command::Measure(Position::Away));
            }
            3 if s.calibration.complete() => radio(-45),
            4 if s.ready => {
                worker.send(Command::Arm);
            }
            5 if s.mode == Mode::Armed => {
                println!("ARMED");
                leave = Some(Instant::now() + pause);
            }
            6 if s.phase == Phase::Pending => println!("REQUESTED"),
            7 if s.phase == Phase::Password => {
                println!("LOCKED");
                radio(-45);
            }
            8 if s.phase == Phase::Open => {
                println!("UNLOCKED");
                exit(0);
            }
            _ => continue,
        }
        step += 1;
    }
    println!("TIMEOUT at step {step}");
    exit(1);
}

#[cfg(not(target_os = "linux"))]
fn main() {}
