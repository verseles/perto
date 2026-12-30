use perto::{
    policy::Phase,
    preferences::Example,
    rules::{Rules, Shortcut},
    session::Boundary,
    simulator::{Action, Level, Simulator},
};

#[test]
fn only_a_new_press_in_the_focused_test_window_works() {
    let mut s = Simulator::new(Example::Watch, Rules::default());
    assert_eq!(s.policy().phase(), Phase::Password);
    s.focus(true);
    s.act(Action::Authenticate);
    let key = Some(Shortcut::Space);
    assert!(!s.key_down("space", key, false));
    s.act(Action::Move(Level::Away));
    s.act(Action::Advance(10));
    assert_eq!(s.policy().phase(), Phase::Locked);
    s.act(Action::Move(Level::Desk));
    s.act(Action::Advance(3));
    assert_eq!(s.policy().phase(), Phase::AwaitKey);
    assert!(!s.key_down("space", key, false));
    assert!(!s.key_down("space", key, true));
    s.key_up("space");
    s.focus(false);
    assert!(!s.key_down("space", key, false));
    s.focus(true);
    assert!(!s.key_down("space", key, true));
    assert!(!s.key_down("P", Some(Shortcut::P), false));
    assert!(s.key_down("space", key, false));
    assert_eq!(s.policy().phase(), Phase::Open);
}

#[test]
fn manual_login_while_away_requires_a_fresh_visit_before_another_exit() {
    let mut s = Simulator::new(Example::Phone, Rules::default());
    for action in [
        Action::Authenticate,
        Action::Move(Level::Away),
        Action::Advance(10),
        Action::Authenticate,
        Action::Advance(120),
    ] {
        s.act(action);
    }
    assert_eq!(s.policy().phase(), Phase::Open);
    assert!(!s.policy().present());
    s.act(Action::Move(Level::Desk));
    s.act(Action::Advance(4));
    assert!(s.policy().present());
    s.act(Action::Move(Level::Lost));
    s.act(Action::Advance(10));
    assert_eq!(s.policy().phase(), Phase::Password);
    s.act(Action::RadioOff);
    assert!(s.policy().fault().is_some());
    s.act(Action::Reset(Boundary::Restart));
    assert!(s.policy().fault().is_none());
    assert_eq!(s.policy().phase(), Phase::Password);
}
