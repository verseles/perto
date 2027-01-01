use super::desktop::Desktop;
use perto::{
    activity::{self, Event, History},
    monitor::{Command, Mode, Snapshot},
    preferences::{self, Example, Preferences, Retention},
    rules::{Rules, Shortcut},
    signal::{Calibration, Position},
    simulator::{self, Action, Level, Simulator},
};
use rune::{Key, KeyEvent, Tx};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Home,
    Settings,
    Test,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Device,
    Calibration,
    Rules,
    Options,
    Activity,
}

#[derive(Clone, Copy)]
pub(super) enum Intent {
    Page(Page),
    Setting(Setting),
    ConfirmClear(bool),
    ClearHistory,
    HistoryPage(usize),
    Section(Section),
    Example(Example),
    Measure(Position),
    Guide,
    CancelGuide,
    Rules(Rules),
    Finish,
    Restore,
    Pause,
    Simulate(Action),
    Live(Command),
    Simulation,
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    Observe,
}

#[derive(Clone, Copy)]
pub(super) enum Setting {
    Login,
    Notifications,
    History,
    Retention(Retention),
    Contrast,
    Motion,
    Large,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Storage {
    Ready,
    Invalid,
    Failed,
}

pub(super) struct Dashboard {
    pub page: Page,
    pub section: Section,
    pub prefs: Preferences,
    pub calibration: Calibration,
    pub sim: Simulator,
    pub live: Option<Snapshot>,
    pub storage: Storage,
    path: Option<PathBuf>,
    focused: bool,
    pub desktop: Desktop,
    pub history: History,
    pub history_page: usize,
    pub confirm_clear: bool,
    pub handle: Option<rune::AppHandle<Self>>,
    pub(super) live_send: Option<Box<dyn Fn(Command) -> bool + Send + Sync>>,
    generation: u64,
}

impl Dashboard {
    pub fn isolated() -> Self {
        Self::new(Preferences::default(), None, Storage::Ready)
    }

    pub fn load() -> Self {
        Self::load_at(preferences::location())
    }

    pub(super) fn load_at(path: Option<PathBuf>) -> Self {
        match path {
            Some(path) => match preferences::load(&path) {
                Ok(prefs) => Self::new(prefs, Some(path), Storage::Ready),
                Err(_) => Self::new(Preferences::default(), Some(path), Storage::Invalid),
            },
            None => Self::new(Preferences::default(), None, Storage::Failed),
        }
    }

    fn new(prefs: Preferences, path: Option<PathBuf>, storage: Storage) -> Self {
        let history = History::open(
            path.as_ref().map(|p| p.with_file_name("activity.json")),
            prefs.options,
            activity::now(),
        );
        Self {
            history,
            history_page: 0,
            confirm_clear: false,
            desktop: Desktop::default(),
            page: if prefs.configured {
                Page::Home
            } else {
                Page::Settings
            },
            section: Section::Device,
            sim: Simulator::new(prefs.example, prefs.rules),
            prefs,
            path,
            storage,
            live: None,
            calibration: Calibration::default(),
            focused: true,
            handle: None,
            live_send: None,
            generation: 0,
        }
    }

    fn save(&mut self) {
        if self.storage == Storage::Invalid {
            return;
        }
        if let Some(path) = &self.path {
            self.storage = if preferences::save(path, &self.prefs).is_ok() {
                Storage::Ready
            } else {
                self.stop_worker();
                Storage::Failed
            };
        }
    }

    pub fn rules(&self) -> Rules {
        self.prefs.rules
    }

    pub fn paused(&self) -> bool {
        self.live
            .as_ref()
            .map_or_else(|| self.sim.policy().paused(), |live| live.paused)
    }

    pub fn mode(&self) -> &'static str {
        if self.page == Page::Test {
            return "Simulação";
        }
        match self.live.as_ref().map(|s| s.mode) {
            None => "Simulação",
            Some(Mode::Reading) => "Somente leitura",
            Some(Mode::Armed) if self.paused() => "Bloqueio pausado",
            Some(Mode::Armed) => "Bloqueio ativo",
            Some(Mode::Unavailable(_)) => "Indisponível",
        }
    }

    pub fn focus(&mut self, focused: bool) {
        self.focused = focused;
        self.sim.focus(focused && self.page == Page::Test);
    }

    fn go(&mut self, page: Page) {
        self.confirm_clear = false;
        self.history_page = 0;
        self.page = page;
        self.focus(self.focused);
    }

    fn rules_changed(&mut self, rules: Rules) {
        if !rules.valid() {
            return;
        }
        self.prefs.rules = rules;
        self.sim.act(Action::Configure(rules));
        self.live_command(Command::Configure(rules));
        self.save();
    }

    fn setting(&mut self, setting: Setting) {
        if self.storage != Storage::Ready {
            return;
        }
        let previous = self.prefs.options;
        let options = &mut self.prefs.options;
        match setting {
            Setting::Login => {
                if let Some(status) = self.desktop.login {
                    self.login(Some(!matches!(
                        status,
                        rune::LoginItemStatus::Enabled | rune::LoginItemStatus::RequiresApproval
                    )));
                }
                return;
            }
            Setting::Notifications => options.notifications = !options.notifications,
            Setting::History => options.history = !options.history,
            Setting::Retention(value) => options.retention = value,
            Setting::Contrast => options.high_contrast = !options.high_contrast,
            Setting::Motion => options.reduce_motion = !options.reduce_motion,
            Setting::Large => options.large_controls = !options.large_controls,
        }
        self.save();
        if self.storage != Storage::Ready {
            self.prefs.options = previous;
            return;
        }
        if previous.notifications != self.prefs.options.notifications {
            self.check_notifications(true);
        }
        if previous.history != self.prefs.options.history {
            self.history_timer();
            if !self.prefs.options.history {
                self.history.clear();
            }
        }
        if self.prefs.options.history {
            self.history
                .expire(self.prefs.options.retention, activity::now());
        }
    }

    pub fn act(&mut self, intent: Intent, tx: &mut Tx) {
        match intent {
            Intent::Page(page) => self.go(page),
            Intent::Setting(setting) => self.setting(setting),
            Intent::ConfirmClear(confirm) => self.confirm_clear = confirm,
            Intent::ClearHistory if self.confirm_clear => {
                self.confirm_clear = false;
                self.history.clear();
                self.history_page = 0;
            }
            Intent::ClearHistory => {}
            Intent::HistoryPage(index) => {
                self.history_page = index;
                tx.scroll_to_instant("settings-scroll", 0., 0.);
            }
            Intent::Section(section) => {
                self.section = section;
                self.go(Page::Settings);
                tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
            }
            Intent::Example(example) => {
                if self.live.is_none() && example != self.prefs.example {
                    self.prefs.example = example;
                    self.calibration = Calibration::default();
                    self.sim.act(Action::Change(example));
                    self.save();
                }
            }
            Intent::Measure(_) | Intent::Guide | Intent::CancelGuide => {
                if self.live.is_some() {
                    self.live_command(match intent {
                        Intent::Measure(position) => Command::Measure(position),
                        Intent::Guide => Command::Guide,
                        _ => Command::CancelGuide,
                    });
                } else {
                    match intent {
                        Intent::Measure(position) => {
                            simulator::measure(&mut self.calibration, position, self.prefs.example)
                        }
                        Intent::Guide => {
                            simulator::guide(&mut self.calibration, self.prefs.example)
                        }
                        _ => self.calibration = Calibration::default(),
                    }
                    if let Some(t) = self.calibration.thresholds()
                        && (self.prefs.rules.near_dbm, self.prefs.rules.far_dbm) != (t.near, t.far)
                    {
                        self.rules_changed(Rules {
                            near_dbm: t.near,
                            far_dbm: t.far,
                            ..self.prefs.rules
                        });
                    }
                }
            }
            Intent::Rules(rules) => self.rules_changed(rules),
            Intent::Finish => {
                self.prefs.configured = true;
                self.save();
                self.go(Page::Home);
            }
            Intent::Restore => {
                self.stop_worker();
                if self.path.is_none() {
                    self.storage = Storage::Failed;
                    return;
                }
                self.storage = Storage::Ready;
                self.prefs = Preferences::default();
                self.history_timer();
                self.history.clear();
                self.sim = Simulator::new(self.prefs.example, self.prefs.rules);
                self.calibration = Calibration::default();
                self.section = Section::Device;
                self.go(Page::Settings);
                self.save();
            }
            Intent::Simulate(action) => {
                if self.focused && self.page == Page::Test {
                    self.sim.act(action);
                    // A changed primary action must never inherit an old key activation.
                    if self.sim.policy().phase() == perto::policy::Phase::AwaitKey {
                        tx.blur();
                    }
                }
            }
            Intent::Pause => {
                let paused = !self.paused();
                if self.live.is_some() {
                    self.live_command(Command::Pause(paused));
                } else {
                    self.sim.act(Action::Pause(paused));
                }
            }
            Intent::Live(command) => self.live_command(command),
            Intent::Simulation => self.stop_worker(),
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            Intent::Observe => self.observe(),
        }
    }

    fn stop_worker(&mut self) {
        if self.live.is_some() {
            self.record(Event::Stopped);
        }
        self.generation += 1;
        self.live_send = None;
        self.live = None;
        self.update_tray();
    }

    fn live_command(&mut self, command: Command) {
        if self.storage != Storage::Ready && matches!(command, Command::Arm) {
            return;
        }
        if let Some(send) = &self.live_send
            && !send(command)
            && let Some(live) = &mut self.live
            && !matches!(live.mode, Mode::Unavailable(_))
        {
            live.mode = Mode::Unavailable(perto::session::Failure::Read);
            live.message = perto::session::Failure::Read.message();
            self.record(Event::RadioFault);
            self.update_tray();
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
    pub(super) fn accept_snapshot(&mut self, generation: u64, snapshot: Snapshot) -> bool {
        if self.generation != generation {
            return false;
        }
        // Only a newly completed measurement can propose rule changes.
        // A late status refresh must not undo edits already queued by the UI.
        if snapshot.rules != self.prefs.rules
            && snapshot.calibration.thresholds().is_some()
            && self.live.as_ref().is_some_and(|old| {
                old.rules == self.prefs.rules && old.calibration != snapshot.calibration
            })
        {
            self.prefs.rules = snapshot.rules;
            self.sim.act(Action::Configure(snapshot.rules));
            self.save();
            if self.storage != Storage::Ready {
                return true;
            }
        }
        if let Some(event) = self
            .live
            .as_ref()
            .and_then(|old| Event::transition(old, &snapshot))
        {
            self.record(event);
        }
        self.live = Some(snapshot);
        self.update_tray();
        true
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    fn observe(&mut self) {
        use perto::{session::Failure, worker::Worker};
        self.stop_worker();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let generation = self.generation;
        let mut initial = Snapshot::new(self.prefs.rules);
        match Worker::start(self.prefs.rules, move |snapshot| {
            handle.update_if(move |s, _| s.accept_snapshot(generation, snapshot));
        }) {
            Ok(worker) => self.live_send = Some(Box::new(move |cmd| worker.send(cmd))),
            Err(_) => {
                initial.mode = Mode::Unavailable(Failure::Read);
                initial.message = Failure::Read.message();
            }
        }
        self.record(if matches!(initial.mode, Mode::Unavailable(_)) {
            Event::RadioFault
        } else {
            Event::Started
        });
        self.live = Some(initial);
        self.update_tray();
    }

    pub fn scene_home(&mut self) {
        *self = Self::isolated();
        self.prefs.configured = true;
        self.go(Page::Home);
        self.sim.act(Action::Authenticate);
    }

    pub fn scene_rules(&mut self) {
        self.scene_home();
        self.go(Page::Settings);
        self.section = Section::Rules;
    }

    pub fn scene_test(&mut self) {
        self.scene_home();
        self.go(Page::Test);
        self.sim.act(Action::Move(Level::Away));
        self.sim.act(Action::Advance(10));
        self.sim.act(Action::Move(Level::Desk));
        self.sim.act(Action::Advance(3));
    }
}

fn key_id(key: &Key) -> (String, Option<Shortcut>) {
    match key {
        Key::Text(value) if value == " " => ("space".into(), Some(Shortcut::Space)),
        Key::Enter => ("enter".into(), Some(Shortcut::Enter)),
        Key::Text(value) if value.eq_ignore_ascii_case("p") => ("p".into(), Some(Shortcut::P)),
        Key::Function(8) => ("f8".into(), Some(Shortcut::F8)),
        Key::Text(value) => (value.to_lowercase(), None),
        _ => (format!("{key:?}"), None),
    }
}

pub(super) fn down(s: &mut Dashboard, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.page != Page::Test {
        return false;
    }
    // Consume these before Rune can turn Space/Enter into a button activation.
    if !s.focused || tx.key_repeat() {
        return true;
    }
    let (id, key) = key_id(&event.key);
    s.sim.key_down(&id, key, false)
}

pub(super) fn up(s: &mut Dashboard, event: &KeyEvent, _: &mut Tx) -> bool {
    if s.page == Page::Test {
        if !s.focused {
            return true;
        }
        s.sim.key_up(&key_id(&event.key).0);
    }
    false
}
