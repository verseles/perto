//! Exercise the real Rune tree and its callbacks, with no personal settings or Windows handle.
use super::*;
use perto::{
    policy::Phase,
    rules::{ReturnMode, Shortcut},
};
use rune::{Key, KeyEvent, Mods, Runtime};

type Ui = Runtime<Dashboard>;

fn runtime(size: (f32, f32), dark: bool) -> Ui {
    let mut rt = app().headless_runtime(size, Env::new(dark, 1.));
    rt.window_focus(true);
    rt.frame(0.);
    rt
}

fn click(rt: &mut Ui, id: &str) {
    let (x, y) = rt.find(id).unwrap_or_else(|| panic!("missing {id}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

fn event(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn press(rt: &mut Ui, key: Key) {
    let key = event(key);
    rt.key(key.clone());
    rt.frame(1. / 60.);
    rt.key_up(key);
    rt.frame(1. / 60.);
}

#[test]
fn setup_and_recalibration_change_the_selected_example_and_rules() {
    let mut rt = runtime(SIZE, false);
    assert_eq!(rt.state.page, Page::Settings);
    assert!(!rt.state.prefs.configured);
    click(&mut rt, "device-phone");
    assert_eq!(rt.state.prefs.example, Example::Phone);
    click(&mut rt, "next");
    assert_eq!(rt.state.section, Section::Calibration);
    click(&mut rt, "measure-away");
    assert_eq!(rt.state.calibration.progress(), (0, 0));
    click(&mut rt, "measure-desk");
    click(&mut rt, "measure-away");
    assert!(rt.state.calibration.accepts(rt.state.rules()));
    assert_ne!(rt.state.rules().far_dbm, -72);
    click(&mut rt, "measure-desk");
    assert_eq!(rt.state.calibration.progress(), (7, 0));
    click(&mut rt, "section-rules");
    assert_eq!(rt.state.rules().mode, ReturnMode::Specific);
    for index in [1, 2, 3, 0] {
        click(&mut rt, &format!("mode-{index}"));
        assert_eq!(rt.state.rules().mode, ReturnMode::ALL[index]);
        assert_eq!(rt.find("key-0").is_some(), index == 0);
    }
    click(&mut rt, "key-3");
    assert_eq!(rt.state.rules().shortcut, Some(Shortcut::F8));
    click(&mut rt, "exit-plus");
    assert_eq!(rt.state.rules().exit_seconds, 11);
    click(&mut rt, "try-settings");
    assert_eq!(rt.state.page, Page::Test);
    assert_eq!(rt.state.sim.policy().rules(), rt.state.rules());
    assert!(rt.state.live.is_none());
}

#[test]
fn a_held_or_repeated_key_cannot_open_the_simulated_session() {
    let mut rt = runtime(SIZE, true);
    click(&mut rt, "nav-test");
    click(&mut rt, "password");
    let space = event(Key::Text(" ".into()));
    rt.key(space.clone());
    rt.frame(1. / 60.);
    for (button, phase) in [
        ("away", Phase::Leaving),
        ("advance-10", Phase::Locked),
        ("desk", Phase::Returning),
        ("wait", Phase::AwaitKey),
    ] {
        click(&mut rt, button);
        assert_eq!(rt.state.sim.policy().phase(), phase, "after {button}");
    }
    rt.repeat_key(space.clone());
    rt.frame(1. / 60.);
    rt.key_up(space);
    rt.frame(1. / 60.);
    assert_eq!(rt.state.sim.policy().phase(), Phase::AwaitKey);
    press(&mut rt, Key::Text("x".into()));
    assert_eq!(rt.state.sim.policy().phase(), Phase::AwaitKey);
    rt.window_focus(false);
    rt.frame(1. / 60.);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        rt.state.sim.policy().phase(),
        Phase::AwaitKey,
        "{:?}",
        rt.state.sim.policy().history()[0]
    );
    rt.window_focus(true);
    rt.frame(1. / 60.);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.sim.policy().phase(), Phase::Open);
    assert!(
        rt.state.sim.policy().history()[0]
            .reason
            .contains("tecla escolhida")
    );
    assert!(rt.state.live.is_none());
}

#[test]
fn keyboard_navigation_scrolls_to_controls_at_minimum_size() {
    for dark in [false, true] {
        let mut rt = runtime(MIN, dark);
        for _ in 0..3 {
            press(&mut rt, Key::Tab);
        }
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.page, Page::Test);
        click(&mut rt, "edit-test");
        assert_eq!(rt.state.section, Section::Rules);
        rt.update(|_, tx| tx.focus_and_reveal("key-2", true));
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        let (_, y) = rt.find("key-2").expect("shortcut");
        assert!((68.0..MIN.1).contains(&y), "hidden key at {y}");
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.rules().shortcut, Some(Shortcut::P));
        // Tab through F8, the four pairs of steppers and the wake switch.
        for _ in 0..11 {
            press(&mut rt, Key::Tab);
        }
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        let (_, y) = rt.find("next").expect("finish");
        assert!((68.0..MIN.1).contains(&y), "hidden finish button at {y}");
        press(&mut rt, Key::Enter);
        assert!(rt.state.prefs.configured);
        assert_eq!(rt.state.page, Page::Home);
        click(&mut rt, "pause");
        assert!(rt.state.paused());
    }
}

#[test]
fn wrong_shortcuts_do_not_activate_the_replacement_password_button() {
    let mut rt = runtime(SIZE, false);
    click(&mut rt, "section-rules");
    click(&mut rt, "key-2");
    for id in ["try-settings", "password", "move", "wait", "bring", "wait"] {
        click(&mut rt, id);
    }
    assert_eq!(rt.state.sim.policy().phase(), Phase::AwaitKey);
    for wrong in [Key::Text(" ".into()), Key::Enter, Key::Function(8)] {
        press(&mut rt, wrong);
        assert_eq!(rt.state.sim.policy().phase(), Phase::AwaitKey);
    }
    press(&mut rt, Key::Text("p".into()));
    assert_eq!(rt.state.sim.policy().phase(), Phase::Open);
}

#[test]
fn recovery_requires_an_explicit_click_and_a_writable_location() {
    use perto::preferences;
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    fs::write(&path, b"invalid").unwrap();
    let mut rt = runtime(SIZE, false);
    rt.update(|s, _| *s = Dashboard::load_at(Some(path.clone())));
    rt.frame(1. / 60.);
    assert!(rt.state.storage == Storage::Invalid);
    assert!(rt.state.live.is_none());
    click(&mut rt, "device-phone");
    assert_eq!(fs::read(&path).unwrap(), b"invalid");
    click(&mut rt, "restore");
    assert!(rt.state.storage == Storage::Ready);
    assert_eq!(
        preferences::load(&path).unwrap(),
        preferences::Preferences::default()
    );
    click(&mut rt, "device-phone");
    assert_eq!(preferences::load(&path).unwrap().example, Example::Phone);
    click(&mut rt, "try-settings");
    click(&mut rt, "password");
    assert_eq!(rt.state.sim.policy().phase(), Phase::Open);
    let restored = Dashboard::load_at(Some(path));
    assert_eq!(restored.prefs.example, Example::Phone);
    assert_eq!(restored.sim.policy().phase(), Phase::Password);
    assert!(restored.live.is_none());
    rt.update(|s, _| *s = Dashboard::load_at(None));
    rt.frame(1. / 60.);
    click(&mut rt, "restore");
    assert!(rt.state.storage == Storage::Failed);
    assert!(rt.state.live.is_none());
}

mod live;

fn focused_enter(rt: &mut Ui, id: &'static str) {
    rt.update(|_, tx| tx.focus_and_reveal(id, true));
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    let (_, y) = rt.find(id).expect(id);
    assert!((68.0..MIN.1).contains(&y), "{id} hidden at {y}");
    press(rt, Key::Enter);
}

#[test]
fn settings_persist_but_test_decisions_and_identifiers_never_enter_local_activity() {
    use perto::{
        activity::Event,
        monitor::{Device, Snapshot},
        preferences::{self, Retention},
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    let log = dir.path().join("activity.json");
    let mut rt = runtime(MIN, true);
    rt.update(|s, _| *s = Dashboard::load_at(Some(path.clone())));
    rt.frame(1. / 60.);
    click(&mut rt, "section-options");
    assert_eq!(rt.state.section, Section::Options);
    for id in [
        "history-enable",
        "retention-day",
        "contrast",
        "large",
        "motion",
    ] {
        focused_enter(&mut rt, id);
    }
    let options = preferences::load(&path).unwrap().options;
    assert!(options.high_contrast && options.reduce_motion && options.large_controls);
    assert!(options.history && !options.notifications);
    assert_eq!(options.retention, Retention::Day);
    assert!(!log.exists());

    click(&mut rt, "nav-test");
    for id in ["password", "move", "wait"] {
        click(&mut rt, id);
    }
    assert!(!log.exists());
    rt.update(|s, _| {
        let mut live = Snapshot::new(s.rules());
        s.live = Some(live.clone());
        live.selected = Some(Device {
            id: 0xdeadbeef,
            name: "private example".into(),
            ..Device::default()
        });
        s.accept_snapshot(0, live.clone());
        for level in -55..-45 {
            live.rssi = Some(level);
            s.accept_snapshot(0, live.clone());
        }
    });
    assert_eq!(rt.state.history.entries().len(), 1);
    assert_eq!(rt.state.history.entries()[0].event, Event::Selected);
    let saved = std::fs::read_to_string(&log).unwrap();
    assert!(!saved.contains("private") && !saved.contains("3735928559"));
    let mut rt = runtime(MIN, true);
    rt.update(|s, _| *s = Dashboard::load_at(Some(path)));
    rt.frame(1. / 60.);
    assert!(rt.state.live.is_none());
    assert_eq!(rt.state.history.entries().len(), 1);
    click(&mut rt, "section-options");
    for id in ["view-history", "clear-history", "keep-history"] {
        focused_enter(&mut rt, id);
    }
    assert!(log.exists());
    for id in ["clear-history", "delete-history", "history-back"] {
        focused_enter(&mut rt, id);
    }
    assert!(!log.exists());
    rt.update(|s, _| s.record(Event::Confirmed));
    assert!(log.exists());
    focused_enter(&mut rt, "history-enable");
    assert!(!rt.state.prefs.options.history && !log.exists());
}

#[test]
fn the_guide_can_be_rehearsed_or_cancelled_at_minimum_size() {
    use perto::signal::Step;
    let mut rt = runtime(MIN, false);
    click(&mut rt, "section-calibration");
    focused_enter(&mut rt, "guide-start");
    assert!(matches!(rt.state.calibration.step(), Some(Step::Walk(_))));
    focused_enter(&mut rt, "guide-stop");
    assert_eq!(rt.state.calibration.progress(), (0, 0));
    for id in ["guide-start", "guide-leave", "guide-return"] {
        focused_enter(&mut rt, id);
    }
    assert_eq!(rt.state.calibration.step(), Some(Step::Done));
    assert!(rt.state.calibration.accepts(rt.state.rules()));
    assert!(rt.state.live.is_none());
    assert!(rt.state.history.entries().is_empty());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_window_icon_is_a_readable_image() {
    assert_eq!(rune::set_app_icon(super::ICON), Ok(()));
}
