use perto::{
    clock::Clock,
    monitor::{Command, Device, Fit, Mode, Monitor, Notice, Source},
    policy::Phase,
    preferences::Example,
    rules::Rules,
    session::{Failure, Limitation, LockError, Session},
    signal::{Position, Reading, Reference},
    simulator::{Action, Level, Simulator},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

#[derive(Clone, Default)]
struct FakeClock(Rc<Cell<Duration>>);

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        self.0.get()
    }
}

#[derive(Clone, Default)]
struct Radio {
    readings: Rc<RefCell<Vec<Reading>>>,
    failure: Rc<Cell<Option<Failure>>>,
}

impl Source for Radio {
    fn poll(&mut self) -> Result<Vec<Reading>, Failure> {
        if let Some(failure) = self.failure.get() {
            return Err(failure);
        }
        Ok(self.readings.take())
    }
}

#[derive(Default, Clone)]
struct SessionSpy {
    requests: Rc<Cell<u32>>,
    error: Rc<Cell<Option<LockError>>>,
    restriction: Option<Limitation>,
}

impl Session for SessionSpy {
    fn limitation(&self) -> Option<Limitation> {
        self.restriction
    }

    fn request_lock(&mut self) -> Result<(), LockError> {
        self.requests.set(self.requests.get() + 1);
        self.error.get().map_or(Ok(()), Err)
    }
}

struct Rig {
    radio: Radio,
    clock: FakeClock,
    session: SessionSpy,
    monitor: Monitor<FakeClock, Radio, SessionSpy>,
}

impl Rig {
    fn new() -> Self {
        Self::with_limit(None)
    }

    fn with_limit(restriction: Option<Limitation>) -> Self {
        Self::build(restriction, false)
    }

    fn build(restriction: Option<Limitation>, rotating: bool) -> Self {
        let radio = Radio::default();
        let clock = FakeClock::default();
        let session = SessionSpy {
            restriction,
            ..SessionSpy::default()
        };
        let devices = [1, 2]
            .into_iter()
            .map(|id| Device {
                id,
                name: "Same name".into(),
                rotating,
                ..Device::default()
            })
            .collect();
        let monitor = Monitor::new(
            clock.clone(),
            radio.clone(),
            session.clone(),
            devices,
            Rules::default(),
        );
        Self {
            radio,
            clock,
            session,
            monitor,
        }
    }

    fn tick(&mut self, seconds: u64) {
        self.clock
            .0
            .set(self.clock.now() + Duration::from_secs(seconds));
        self.monitor.tick();
    }

    fn send(&mut self, id: u64, dbm: i16, n: u64) {
        for _ in 0..n {
            self.radio.readings.borrow_mut().push(Reading {
                at: self.clock.now() + Duration::from_secs(1),
                device: Reference::Native(id),
                dbm,
            });
            self.tick(1);
        }
    }

    fn select(&mut self) {
        self.send(3, -50, 4);
        self.send(1, -50, 2);
        assert!(self.monitor.status().devices.is_empty());
        self.send(1, -50, 1);
        assert_eq!(self.monitor.status().devices.len(), 1);
        self.monitor.command(Command::Select(1));
    }

    fn calibrate(&mut self, far: i16) {
        self.select();
        self.monitor.command(Command::Measure(Position::Desk));
        self.send(1, -50, 7);
        self.monitor.command(Command::Measure(Position::Away));
        self.send(1, far, 7);
        self.send(1, -50, 6);
    }

    fn armed() -> Self {
        let mut rig = Self::new();
        rig.calibrate(-80);
        assert!(rig.monitor.status().ready);
        rig.monitor.command(Command::Arm);
        assert_eq!(rig.monitor.status().mode, Mode::Armed);
        rig
    }
}

#[test]
fn prediction_does_not_lock_and_overlapping_calibration_cannot_arm() {
    let mut rig = Rig::new();
    rig.calibrate(-54);
    assert!(rig.monitor.status().calibration.complete());
    assert!(!rig.monitor.status().ready);
    rig.monitor.command(Command::Arm);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    rig.send(1, -90, 12);
    assert_eq!(rig.session.requests.get(), 0);
    assert!(rig.monitor.status().message.contains("teria solicitado"));
}

#[test]
fn a_real_request_needs_confirmation_then_a_new_visit_after_system_unlock() {
    let mut rig = Rig::armed();
    rig.send(1, -89, 12);
    assert_eq!(rig.session.requests.get(), 1);
    assert_eq!(rig.monitor.status().phase, Phase::Pending);
    rig.monitor.notice(Notice::Locked);
    assert_eq!(rig.monitor.status().phase, Phase::Password);
    rig.send(1, -45, 10);
    assert_eq!(rig.monitor.status().phase, Phase::Password);
    rig.monitor.notice(Notice::Unlocked);
    rig.send(1, -90, 40);
    assert_eq!(rig.session.requests.get(), 1);
    rig.send(1, -48, 6);
    rig.send(1, -90, 12);
    assert_eq!(rig.session.requests.get(), 2);
}

#[test]
fn read_error_at_the_deadline_and_a_late_confirmation_never_loop() {
    let mut rig = Rig::armed();
    rig.radio.failure.set(Some(Failure::Radio));
    rig.tick(10);
    assert_eq!(rig.monitor.status().mode, Mode::Unavailable(Failure::Radio));
    assert_eq!(rig.session.requests.get(), 0);
    for err in [
        LockError::Cancelled,
        LockError::Failed,
        LockError::Denied,
        LockError::Timeout,
    ] {
        let mut rig = Rig::armed();
        if err != LockError::Timeout {
            rig.session.error.set(Some(err));
        }
        rig.tick(10);
        rig.tick(5);
        assert_eq!(
            rig.monitor.status().mode,
            Mode::Unavailable(Failure::Lock(err))
        );
        rig.monitor.notice(Notice::Locked);
        rig.send(1, -50, 10);
        rig.send(1, -90, 40);
        assert_eq!(rig.session.requests.get(), 1);
    }
}

#[test]
fn pause_device_change_and_restart_disarm_or_cancel_counts() {
    let mut rig = Rig::armed();
    rig.send(1, -88, 7);
    rig.monitor.command(Command::Pause(true));
    rig.tick(100);
    rig.monitor.command(Command::Pause(false));
    rig.send(1, -92, 20);
    rig.send(2, -48, 5);
    rig.monitor.command(Command::Select(2));
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    assert!(!rig.monitor.status().calibration.complete());
    rig.monitor.command(Command::Arm);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    assert_eq!(rig.session.requests.get(), 0);
    assert_eq!(Rig::new().monitor.status().mode, Mode::Reading);
}

#[test]
fn selecting_a_row_that_just_went_quiet_keeps_the_current_observation() {
    let mut rig = Rig::armed();
    rig.send(2, -48, 4);
    let selected = rig.monitor.status().selected.clone();
    rig.clock.0.set(rig.clock.now() + Duration::from_secs(30));
    rig.monitor.command(Command::Select(2));
    assert_eq!(rig.monitor.status().selected, selected);
    assert_eq!(rig.monitor.status().mode, Mode::Armed);
    assert_eq!(rig.session.requests.get(), 0);
}

#[test]
fn a_device_with_a_rotating_address_can_be_chosen_and_measured_but_never_armed() {
    let mut rig = Rig::build(None, true);
    rig.calibrate(-80);
    let status = rig.monitor.status();
    assert_eq!(status.fit, Some(Fit::Rotating));
    assert!(status.calibration.complete() && !status.ready);
    rig.monitor.command(Command::Arm);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
}

#[test]
fn a_device_heard_too_rarely_is_explained_and_recovers() {
    let mut rig = Rig::new();
    for _ in 0..3 {
        rig.send(1, -50, 1);
        rig.tick(4);
    }
    rig.monitor.command(Command::Select(1));
    rig.tick(1);
    assert_eq!(rig.monitor.status().fit, Some(Fit::Checking));
    for _ in 0..5 {
        rig.send(1, -50, 1);
        rig.tick(4);
    }
    assert_eq!(rig.monitor.status().fit, Some(Fit::Sparse));
    assert!(!rig.monitor.status().ready);
    rig.send(1, -50, 4);
    assert_eq!(rig.monitor.status().fit, Some(Fit::Good));
    // In silence the chosen row stays, without a level that looks live.
    rig.tick(40);
    assert_eq!(rig.monitor.status().devices.len(), 1);
    assert!(rig.monitor.status().levels.is_empty());
}

#[test]
fn the_list_shows_live_levels_with_the_closest_device_first() {
    let mut rig = Rig::new();
    let order =
        |rig: &Rig| -> Vec<u64> { rig.monitor.status().devices.iter().map(|d| d.id).collect() };
    for _ in 0..4 {
        rig.send(1, -80, 1);
        rig.send(2, -50, 1);
    }
    assert_eq!(order(&rig), [2, 1]);
    assert_eq!(rig.monitor.status().levels[&1], -80);
    assert!(rig.monitor.status().fit.is_none());
    for _ in 0..8 {
        rig.send(1, -40, 1);
        rig.send(2, -50, 1);
    }
    assert_eq!(order(&rig), [1, 2]);
    assert!(rig.monitor.status().levels[&1] > -45);
    // A slow advertiser stays on the list, and a device that left does not.
    rig.tick(20);
    assert_eq!(order(&rig).len(), 2);
    rig.tick(20);
    assert!(order(&rig).is_empty());
}

#[test]
fn selecting_the_current_device_again_keeps_it_armed_and_calibrated() {
    let mut rig = Rig::armed();
    let before = rig.monitor.status().clone();
    rig.monitor.command(Command::Select(1));
    assert_eq!(rig.monitor.status(), &before);
    assert_eq!(rig.monitor.status().mode, Mode::Armed);
}

#[test]
fn changing_a_device_never_resumes_a_paused_observation() {
    let mut rig = Rig::armed();
    rig.monitor.command(Command::Pause(true));
    rig.send(2, -48, 4);
    rig.monitor.command(Command::Select(2));
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    assert!(rig.monitor.status().paused);
    assert!(!rig.monitor.status().ready);
    rig.monitor.command(Command::Measure(Position::Desk));
    rig.send(2, -48, 9);
    rig.send(2, -89, 15);
    assert_eq!(rig.monitor.status().rssi, None);
    assert_eq!(rig.monitor.status().preview, None);
    assert_eq!(rig.monitor.status().calibration.progress(), (0, 0));
    rig.monitor.command(Command::Pause(false));
    rig.send(2, -48, 1);
    assert_eq!(rig.monitor.status().rssi, Some(-48));
    assert_eq!(rig.session.requests.get(), 0);
}

#[test]
fn changing_reference_or_receiving_only_an_unlock_cannot_erase_a_pending_request() {
    let mut rig = Rig::armed();
    rig.tick(10);
    assert_eq!(rig.monitor.status().phase, Phase::Pending);
    rig.send(2, -49, 3);
    let original = rig.monitor.status().selected.clone();
    rig.monitor.command(Command::Select(2));
    assert_eq!(rig.monitor.status().selected, original);
    assert_eq!(rig.monitor.status().phase, Phase::Pending);
    rig.tick(2);
    assert_eq!(
        rig.monitor.status().mode,
        Mode::Unavailable(Failure::Lock(LockError::Timeout))
    );
    assert_eq!(rig.session.requests.get(), 1);

    let mut rig = Rig::armed();
    rig.tick(10);
    rig.monitor.notice(Notice::Unlocked);
    assert_eq!(
        rig.monitor.status().mode,
        Mode::Unavailable(Failure::Session)
    );
    rig.send(1, -50, 6);
    rig.send(1, -88, 20);
    assert_eq!(rig.session.requests.get(), 1);
}

#[test]
fn virtual_events_have_no_path_to_an_armed_session() {
    let rig = Rig::armed();
    let mut sim = Simulator::new(Example::Phone, Rules::default());
    for action in [
        Action::Authenticate,
        Action::Move(Level::Away),
        Action::Advance(10),
        Action::Move(Level::Desk),
        Action::Advance(10),
        Action::RadioOff,
        Action::Sleep(28_800),
    ] {
        sim.act(action);
    }
    assert!(
        sim.policy()
            .history()
            .iter()
            .any(|e| e.phase == Phase::Pending)
    );
    assert_eq!(rig.session.requests.get(), 0);
    assert_eq!(rig.monitor.status().mode, Mode::Armed);
    assert_eq!(rig.monitor.status().phase, Phase::Open);
}

#[test]
fn arming_requires_recent_continuous_presence_even_with_a_near_median() {
    let mut rig = Rig::new();
    rig.calibrate(-80);
    assert!(rig.monitor.status().ready);
    rig.send(1, -65, 1);
    assert_eq!(rig.monitor.status().rssi, Some(-50));
    rig.monitor.command(Command::Arm);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    rig.send(1, -50, 3);
    assert!(!rig.monitor.status().ready);
    rig.send(1, -50, 1);
    assert!(rig.monitor.status().ready);
    rig.clock.0.set(rig.clock.now() + Duration::from_secs(3));
    rig.monitor.command(Command::Arm);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    assert!(!rig.monitor.status().ready);
}

#[test]
fn a_newer_packet_in_the_same_poll_can_cancel_an_expiring_departure() {
    let mut rig = Rig::armed();
    rig.send(1, -90, 11);
    assert_eq!(rig.monitor.status().phase, Phase::Leaving);
    for (millis, dbm) in [(900, -90), (990, -50)] {
        rig.radio.readings.borrow_mut().push(Reading {
            device: Reference::Native(1),
            at: rig.clock.now() + Duration::from_millis(millis),
            dbm,
        });
    }
    rig.tick(1);
    assert_eq!(rig.session.requests.get(), 0);
    assert_eq!(rig.monitor.status().phase, Phase::Open);
}

#[test]
fn partial_measurements_expire_instead_of_mixing_separate_visits() {
    let mut rig = Rig::new();
    rig.select();
    rig.monitor.command(Command::Measure(Position::Desk));
    rig.tick(14);
    assert!(rig.monitor.status().calibration.capturing().is_some());
    rig.tick(1);
    assert!(rig.monitor.status().calibration.interrupted());
    rig.monitor.command(Command::Measure(Position::Desk));
    rig.send(1, -50, 7);
    rig.monitor.command(Command::Measure(Position::Away));
    rig.send(1, -82, 4);
    rig.tick(3);
    rig.send(1, -86, 5);
    let series = &rig.monitor.status().calibration;
    assert_eq!(series.progress(), (7, 0));
    assert!(series.interrupted());
    rig.monitor.command(Command::Measure(Position::Away));
    rig.send(1, -80, 2);
    rig.monitor.command(Command::Pause(true));
    rig.monitor.command(Command::Pause(false));
    rig.send(1, -85, 5);
    assert_eq!(rig.monitor.status().calibration.progress(), (7, 0));
    rig.monitor.command(Command::Measure(Position::Away));
    rig.send(1, -84, 7);
    rig.send(1, -45, 6);
    assert!(rig.monitor.status().ready);
    assert!(!rig.monitor.status().calibration.interrupted());
    assert_eq!(rig.session.requests.get(), 0);
}

#[test]
fn read_only_result_remains_visible_on_return_and_is_scoped_to_one_setup() {
    let mut rig = Rig::new();
    rig.calibrate(-80);
    rig.send(1, -90, 11);
    assert_eq!(rig.monitor.status().countdown, Some(1));
    rig.send(1, -90, 1);
    assert_eq!(rig.monitor.status().countdown, None);
    rig.send(1, -45, 6);
    let status = rig.monitor.status();
    assert!(status.ready && status.preview.is_some());
    assert_ne!(status.preview, Some(status.message));
    assert_eq!(rig.session.requests.get(), 0);
    rig.monitor.command(Command::Measure(Position::Desk));
    assert_eq!(rig.monitor.status().preview, None);
    rig.send(1, -50, 4);
    rig.monitor.notice(Notice::Locked);
    assert!(rig.monitor.status().calibration.interrupted());
    assert!(!rig.monitor.status().ready);
}

#[test]
fn unsupported_session_can_measure_and_preview_but_cannot_be_armed() {
    for reason in [
        Limitation::Desktop,
        Limitation::Logind,
        Limitation::Locker,
        Limitation::MacSession,
    ] {
        let mut rig = Rig::with_limit(Some(reason));
        rig.calibrate(-80);
        assert_eq!(rig.monitor.status().limitation, Some(reason));
        assert!(!rig.monitor.status().ready);
        rig.monitor.command(Command::Arm);
        assert_eq!(rig.monitor.status().mode, Mode::Reading);
        rig.send(1, -90, 12);
        assert!(rig.monitor.status().preview.is_some());
        assert_eq!(rig.session.requests.get(), 0);
    }
}

#[test]
fn guide_ignores_the_walk_and_needs_a_fresh_return_even_when_previously_armed() {
    use perto::signal::{Step, WALK_SECONDS};
    let mut rig = Rig::armed();
    rig.monitor.command(Command::Guide);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    rig.send(1, -45, 7);
    assert_eq!(
        rig.monitor.status().calibration.step(),
        Some(Step::Walk(WALK_SECONDS))
    );
    rig.send(1, -70, WALK_SECONDS - 1);
    assert_eq!(rig.monitor.status().calibration.step(), Some(Step::Walk(1)));
    assert_eq!(rig.monitor.status().calibration.progress(), (7, 0));
    rig.send(1, -85, 7);
    let status = rig.monitor.status();
    assert_eq!(status.calibration.step(), Some(Step::Return));
    assert_eq!(
        status.calibration.central_range(Position::Away),
        Some((-85, -85))
    );
    assert_eq!(
        status.calibration.central_range(Position::Desk),
        Some((-45, -45))
    );
    assert!(status.calibration.accepts(status.rules));
    rig.monitor.command(Command::Arm);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    rig.send(1, -45, 7);
    assert_eq!(rig.monitor.status().calibration.step(), Some(Step::Done));
    assert!(rig.monitor.status().ready);
    assert_eq!(rig.monitor.status().mode, Mode::Reading);
    assert_eq!(rig.session.requests.get(), 0);
}

#[test]
fn guide_handles_interruption_overlap_and_cancellation_without_consent() {
    use perto::signal::{Step, WALK_SECONDS};
    let mut rig = Rig::new();
    rig.select();
    rig.monitor.command(Command::Guide);
    rig.send(1, -50, 7);
    rig.monitor.command(Command::Pause(true));
    rig.monitor.command(Command::Pause(false));
    rig.send(1, -90, 20);
    assert_eq!(rig.monitor.status().calibration.step(), None);
    assert!(rig.monitor.status().calibration.interrupted());
    rig.monitor.command(Command::Guide);
    rig.send(1, -45, 7);
    rig.tick(WALK_SECONDS);
    rig.send(1, -48, 7);
    assert_eq!(rig.monitor.status().calibration.step(), Some(Step::Retry));
    assert!(!rig.monitor.status().ready);
    rig.monitor.command(Command::CancelGuide);
    assert_eq!(rig.monitor.status().calibration.progress(), (0, 0));
    rig.monitor.command(Command::Guide);
    rig.send(1, -45, 7);
    rig.tick(WALK_SECONDS);
    rig.tick(15);
    assert!(rig.monitor.status().calibration.interrupted());
    assert_eq!(rig.monitor.status().calibration.progress(), (7, 0));
    assert_eq!(rig.session.requests.get(), 0);
}
