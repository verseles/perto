use perto::{
    policy::{Effect, Event, Phase, Policy},
    rules::{ReturnMode, Rules, Shortcut},
    session::{Boundary, Failure, LockError},
    signal::{Reading, Reference},
};
use std::time::Duration;

const ID: Reference = Reference::PublicAddress(42);
const KEY: Event = Event::FreshKey(Some(Shortcut::Space));
const HOUR: u64 = 3_600_000;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn sample(p: &mut Policy, at: u64, dbm: i16) -> Effect {
    p.apply(
        ms(at),
        Event::Sample(Reading {
            device: ID,
            at: ms(at),
            dbm,
        }),
    )
}

fn signed_in(rules: Rules) -> Policy {
    let mut p = Policy::new(ID, rules);
    p.apply(ms(0), Event::SimulatedPassword);
    p
}

fn present(rules: Rules) -> Policy {
    let mut p = signed_in(rules);
    for t in [0, 1000, 2000, 2999] {
        sample(&mut p, t, -58);
    }
    assert!(!p.present());
    sample(&mut p, 3000, -58);
    assert!(p.present());
    p
}

/// With the three-second rolling window, -72 becomes the median at 5 s.
fn pending(rules: Rules) -> Policy {
    let mut p = present(rules);
    sample(&mut p, 4000, -72);
    sample(&mut p, 4500, -72);
    for t in 5..15 {
        assert_eq!(sample(&mut p, t * 1000, -72), Effect::None);
    }
    assert_eq!(p.phase(), Phase::Leaving);
    assert_eq!(sample(&mut p, 14_999, -72), Effect::None);
    assert_eq!(sample(&mut p, 15_000, -72), Effect::RequestLock);
    assert_eq!(p.phase(), Phase::Pending);
    p
}

fn locked(rules: Rules) -> Policy {
    let mut p = pending(rules);
    p.apply(ms(15_001), Event::LockConfirmed);
    p
}

fn returned(rules: Rules) -> Policy {
    let mut p = locked(rules);
    assert_eq!(p.phase(), Phase::Locked);
    for t in [16_000, 17_000, 18_999] {
        assert_eq!(sample(&mut p, t, -58), Effect::None);
        assert_eq!(p.phase(), Phase::Returning);
    }
    sample(&mut p, 19_000, -58);
    p
}

#[test]
fn boundaries_confirmation_and_wrong_or_stale_reference() {
    let mut p = pending(Rules::default());
    assert_eq!(sample(&mut p, 16_000, -85), Effect::None);
    assert_eq!(p.phase(), Phase::Pending);
    p.apply(ms(16_100), Event::LockConfirmed);
    assert_eq!(p.phase(), Phase::Locked);
    for (device, t) in [
        (ID, 16_050),
        (Reference::PublicAddress(81), 16_900),
        (ID, 12_000),
    ] {
        p.apply(
            ms(17_000),
            Event::Sample(Reading {
                device,
                at: ms(t),
                dbm: -48,
            }),
        );
    }
    assert_eq!(p.rssi(), None);
    assert_eq!(p.phase(), Phase::Locked);
    p.apply(ms(17_001), KEY);
    assert_eq!(p.phase(), Phase::Locked);
}

#[test]
fn four_modes_and_unconfigured_key_fail_closed() {
    let mut p = returned(Rules::default());
    assert_eq!(p.phase(), Phase::AwaitKey);
    p.apply(ms(19_001), Event::FreshKey(Some(Shortcut::P)));
    assert_eq!(p.phase(), Phase::AwaitKey);
    p.apply(ms(19_002), KEY);
    assert_eq!(p.phase(), Phase::Open);
    let mut any = returned(Rules {
        mode: ReturnMode::Any,
        ..Rules::default()
    });
    assert_eq!(any.phase(), Phase::AwaitKey);
    any.apply(ms(19_001), Event::FreshKey(None));
    assert_eq!(any.phase(), Phase::Open);
    assert_eq!(
        returned(Rules {
            mode: ReturnMode::Automatic,
            ..Rules::default()
        })
        .phase(),
        Phase::Open
    );
    for rules in [
        Rules {
            mode: ReturnMode::Password,
            ..Rules::default()
        },
        Rules {
            shortcut: None,
            ..Rules::default()
        },
    ] {
        let mut p = locked(rules);
        for t in 16..25 {
            sample(&mut p, t * 1000, -40);
        }
        p.apply(ms(25_000), KEY);
        assert_eq!(p.phase(), Phase::Password);
    }
}

#[test]
fn loss_of_proximity_before_key_revokes_permission() {
    for event in [
        Event::Lost,
        Event::Pause(true),
        Event::Sample(Reading {
            device: ID,
            at: ms(19_100),
            dbm: -59,
        }),
    ] {
        let mut p = returned(Rules::default());
        p.apply(ms(19_100), event);
        p.apply(ms(19_101), KEY);
        assert_eq!(p.phase(), Phase::Locked);
    }
    let mut p = returned(Rules::default());
    p.apply(ms(22_000), KEY);
    assert_eq!(p.phase(), Phase::Locked);
}

#[test]
fn no_presence_no_lock_and_middle_band_cancels_both_counts() {
    let mut p = signed_in(Rules::default());
    for t in 0..30 {
        assert_eq!(sample(&mut p, t * 1000, -85), Effect::None);
    }
    assert_eq!(p.apply(ms(60_000), Event::Tick), Effect::None);
    assert_eq!(p.phase(), Phase::Open);

    let mut p = present(Rules::default());
    for t in 4..15 {
        sample(&mut p, t * 1000, -79);
    }
    sample(&mut p, 14_999, -70);
    assert_eq!(p.phase(), Phase::Open);
    for t in 15..40 {
        assert_eq!(
            sample(&mut p, t * 1000, if t % 2 == 0 { -75 } else { -69 }),
            Effect::None
        );
    }
    assert!(p.present());
    let mut p = locked(Rules::default());
    for t in 16..19 {
        sample(&mut p, t * 1000, -50);
    }
    sample(&mut p, 18_999, -60);
    assert_eq!(p.phase(), Phase::Locked);
}

#[test]
fn lost_signal_vs_fault_and_manual_reentry_far_from_device() {
    let mut p = present(Rules::default());
    assert_eq!(p.apply(ms(12_999), Event::Tick), Effect::None);
    assert_eq!(p.apply(ms(13_000), Event::Tick), Effect::RequestLock);
    p.apply(ms(13_200), Event::LockConfirmed);
    assert_eq!(p.phase(), Phase::Password);
    p.apply(ms(14_000), Event::SystemOpened);
    for t in 15..60 {
        assert_eq!(sample(&mut p, t * 1000, -99), Effect::None);
    }
    for failure in [
        Failure::Radio,
        Failure::Read,
        Failure::Permission,
        Failure::Identity,
        Failure::Session,
    ] {
        let mut p = present(Rules::default());
        p.apply(ms(4000), Event::Failure(failure));
        assert_eq!(p.fault(), Some(failure));
        assert_eq!(p.apply(ms(100_000), Event::Tick), Effect::None);
        assert!(!p.present());
    }
}

#[test]
fn a_pending_request_is_neither_a_confirmation_nor_a_retry_loop() {
    for error in [LockError::Timeout, LockError::Denied, LockError::Failed] {
        let mut p = pending(Rules::default());
        if error == LockError::Timeout {
            p.apply(ms(19_999), Event::Tick);
            assert_eq!(p.phase(), Phase::Pending);
            p.apply(ms(20_000), Event::Tick);
        } else {
            p.apply(ms(15_001), Event::Failure(Failure::Lock(error)));
        }
        assert_eq!(p.fault(), Some(Failure::Lock(error)));
        for t in 20..60 {
            assert_eq!(sample(&mut p, t * 1000, -80), Effect::None);
        }
        p.apply(ms(60_000), Event::LockConfirmed);
        assert_eq!(p.phase(), Phase::Password);
    }
}

#[test]
fn external_boundaries_and_changed_device_never_authorize_return() {
    for cause in [
        Boundary::Boot,
        Boundary::Logout,
        Boundary::ManualLock,
        Boundary::Inactivity,
        Boundary::Restart,
        Boundary::Hibernate,
        Boundary::Unknown,
    ] {
        let mut p = returned(Rules::default());
        p.apply(ms(20_000), Event::Reset(cause));
        for t in 21..30 {
            sample(&mut p, t * 1000, -40);
        }
        p.apply(ms(30_000), KEY);
        assert_eq!(p.phase(), Phase::Password);
    }
    let mut p = returned(Rules::default());
    p.apply(ms(20_000), Event::Change(Reference::PublicAddress(43)));
    sample(&mut p, 21_000, -55);
    assert_eq!(p.rssi(), None);
    assert_eq!(p.phase(), Phase::Password);
    let mut p = present(Rules::default());
    p.apply(ms(4000), Event::LockConfirmed);
    assert_eq!(p.phase(), Phase::Password);
}

fn approach_before(p: &mut Policy, deadline: u64) {
    for left in [4000, 3000, 2000, 1000, 1] {
        sample(p, deadline - left, -48);
    }
    assert_eq!(p.phase(), Phase::AwaitKey);
}

#[test]
fn exact_absence_is_measured_from_departure_not_confirmation() {
    let deadline = 5000 + 30 * 60_000;
    let mut p = locked(Rules::default());
    approach_before(&mut p, deadline);
    p.apply(ms(deadline), KEY);
    assert_eq!(p.phase(), Phase::Password);
    assert!(p.history()[0].reason.contains("ausência"));
}

#[test]
fn absolute_validity_including_the_millisecond_before_and_while_waiting_for_a_key() {
    let rules = Rules {
        absence_minutes: 600,
        ..Rules::default()
    };
    for delay in [0, 1] {
        let mut p = locked(rules);
        approach_before(&mut p, 8 * HOUR);
        p.apply(ms(8 * HOUR - 1 + delay), KEY);
        assert_eq!(
            p.phase(),
            if delay == 0 {
                Phase::Open
            } else {
                Phase::Password
            }
        );
    }
}

#[test]
fn bluetooth_returns_do_not_refresh_validity_or_lock_an_open_session() {
    let rules = Rules {
        mode: ReturnMode::Automatic,
        ..Rules::default()
    };
    let mut p = returned(rules);
    for t in 20..=28_800 {
        assert_eq!(sample(&mut p, t * 1000, -48), Effect::None);
    }
    assert_eq!(p.phase(), Phase::Open);
    assert!(p.history()[0].reason.contains("Validade"));
    p.apply(
        ms(8 * HOUR),
        Event::Configure(Rules {
            validity_hours: 24,
            ..rules
        }),
    );
    for t in 1..=12 {
        sample(&mut p, 8 * HOUR + t * 1000, -80);
    }
    assert_eq!(p.phase(), Phase::Pending);
    p.apply(ms(8 * HOUR + 12_100), Event::LockConfirmed);
    assert_eq!(p.phase(), Phase::Password);
    p.apply(ms(8 * HOUR + 13_000), Event::SimulatedPassword);
    for t in 14..=18 {
        sample(&mut p, 8 * HOUR + t * 1000, -45);
    }
    for t in 19..=30 {
        sample(&mut p, 8 * HOUR + t * 1000, -88);
    }
    p.apply(ms(8 * HOUR + 30_500), Event::LockConfirmed);
    assert_eq!(p.phase(), Phase::Locked);
}

#[test]
fn shortening_a_limit_takes_effect_immediately_and_lengthening_cannot_resurrect_it() {
    let rules = Rules {
        absence_minutes: 600,
        ..Rules::default()
    };
    let mut p = locked(rules);
    approach_before(&mut p, 2 * HOUR);
    p.apply(
        ms(2 * HOUR),
        Event::Configure(Rules {
            validity_hours: 2,
            ..rules
        }),
    );
    assert_eq!(p.phase(), Phase::Password);
    p.apply(ms(2 * HOUR), Event::Configure(rules));
    p.apply(ms(2 * HOUR), KEY);
    assert_eq!(p.phase(), Phase::Password);
    let mut p = locked(rules);
    p.apply(
        ms(8 * HOUR),
        Event::Configure(Rules {
            validity_hours: 12,
            ..rules
        }),
    );
    assert_eq!(p.phase(), Phase::Password);
}

#[test]
fn suspension_rollback_and_pause_cannot_extend_authorization() {
    let mut p = returned(Rules::default());
    p.apply(ms(19_020), Event::Suspend);
    assert_eq!(p.phase(), Phase::Password);
    let mut p = returned(Rules::default());
    p.apply(ms(18_999), KEY);
    assert_eq!(p.phase(), Phase::Password);
    let rules = Rules {
        password_on_wake: false,
        ..Rules::default()
    };
    let mut p = locked(rules);
    p.apply(ms(20_000), Event::Suspend);
    assert_eq!(p.phase(), Phase::Locked);
    p.apply(ms(31 * 60_000), Event::Suspend);
    assert_eq!(p.phase(), Phase::Password);
    let mut p = present(rules);
    for t in 4..10 {
        sample(&mut p, t * 1000, -76);
    }
    p.apply(ms(10_000), Event::Pause(true));
    assert_eq!(p.phase(), Phase::Open);
    for t in 10..40 {
        assert_eq!(sample(&mut p, t * 1000, -98), Effect::None);
    }
    assert_eq!(p.apply(ms(8 * HOUR), Event::Pause(false)), Effect::None);
    assert!(!p.present());
    assert!(p.history().iter().any(|e| e.reason.contains("Validade")));
}

#[test]
fn alternating_silence_and_weak_readings_never_restart_a_departure() {
    let mut p = present(Rules::default());
    for t in [4000, 4500, 5000, 6000, 7000] {
        sample(&mut p, t, -81);
    }
    assert_eq!(p.remaining(), Some(ms(8000)));
    p.apply(ms(10_000), Event::Tick);
    assert_eq!(p.remaining(), Some(ms(5000)));
    sample(&mut p, 11_000, -90);
    p.apply(ms(14_999), Event::Tick);
    assert_eq!(p.remaining(), Some(ms(1)));
    assert_eq!(p.apply(ms(15_000), Event::Tick), Effect::RequestLock);
    p.apply(ms(15_500), Event::LockConfirmed);
    assert_eq!(p.phase(), Phase::Password);
}

#[test]
fn loss_timeout_can_be_shorter_than_the_filter_window() {
    let mut p = present(Rules {
        exit_seconds: 2,
        ..Rules::default()
    });
    assert_eq!(p.apply(ms(4999), Event::Tick), Effect::None);
    assert_eq!(p.apply(ms(5000), Event::Tick), Effect::RequestLock);
    assert_eq!(p.apply(ms(5001), Event::Tick), Effect::None);
    p.apply(ms(5100), Event::LockConfirmed);
    assert_eq!(p.phase(), Phase::Password);
}
