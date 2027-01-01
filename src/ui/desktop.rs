//! Native desktop integration. Never constructed for CLI tools, scenes or tests.
use super::state::{Dashboard, Intent, Storage};
use perto::{
    activity::{self, Event},
    monitor::{Command, Mode, Snapshot},
};
use rune::{AppHandle, LoginItemStatus, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use rune_notify::{Identity, Notification, Permission};
use std::{sync::mpsc, time::Duration};

pub(super) const ID: &str = "com.verseles.perto";
const NOTIFICATION: &str = "perto.monitor";

#[derive(Default)]
pub(super) struct Desktop {
    tray: Option<Tray>,
    menu: Option<Menu>,
    pub visible: Option<bool>,
    pub login: Option<LoginItemStatus>,
    pub busy: bool,
    pub login_error: bool,
    pub permission: Option<Permission>,
    pub notify_error: bool,
    revision: u64,
    timer: Option<mpsc::Sender<()>>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Menu {
    #[default]
    Simulation,
    Scanning,
    Monitoring(bool),
}

impl Menu {
    fn from_live(snapshot: Option<&Snapshot>) -> Self {
        match snapshot {
            None => Self::Simulation,
            Some(live) if live.selected.is_some() && !matches!(live.mode, Mode::Unavailable(_)) => {
                Self::Monitoring(live.paused)
            }
            Some(_) => Self::Scanning,
        }
    }

    fn items(self) -> Vec<TrayItem> {
        let mut items = vec![TrayItem::action("open", "Abrir Perto")];
        if let Self::Monitoring(paused) = self {
            items.push(if paused {
                TrayItem::action("resume", "Retomar monitoramento")
            } else {
                TrayItem::action("pause", "Pausar monitoramento")
            });
        }
        if self != Self::Simulation {
            items.push(TrayItem::action("stop", "Encerrar observação"));
        }
        items.extend([
            TrayItem::Separator,
            TrayItem::action("quit", "Sair do Perto"),
        ]);
        items
    }

    // A stale menu click must never invert a command or authorize locking.
    fn action(self, id: &str) -> Option<Intent> {
        match (self, id) {
            (Self::Monitoring(false), "pause") => Some(Intent::Live(Command::Pause(true))),
            (Self::Monitoring(true), "resume") => Some(Intent::Live(Command::Pause(false))),
            (_, "stop") if self != Self::Simulation => Some(Intent::Simulation),
            _ => None,
        }
    }
}

fn tray_icon() -> TrayIcon {
    // The two arcs and dot from the Perto mark, sampled at menu bar resolution.
    let mut pixels = Vec::with_capacity(44 * 44 * 4);
    for y in 0..44 {
        for x in 0..44 {
            let dx = x as f32 - 21.5;
            let dy = y as f32 - 21.5;
            let r = dx.hypot(dy);
            let mut ink = (4.0 - r).clamp(0., 1.);
            if dx.abs() >= dy.abs() {
                for radius in [10., 17.] {
                    ink = ink.max((2.2 - (r - radius).abs()).clamp(0., 1.));
                }
            }
            if cfg!(target_os = "macos") {
                pixels.extend_from_slice(&[0, 0, 0, (255. * ink).round() as u8]);
            } else {
                let corner = (dx.abs() - 12.).max(0.).hypot((dy.abs() - 12.).max(0.));
                let alpha = (9.5 - corner).clamp(0., 1.);
                pixels.extend_from_slice(&[
                    (72. + 183. * ink) as u8,
                    (86. + 169. * ink) as u8,
                    (223. + 32. * ink) as u8,
                    (255. * alpha) as u8,
                ]);
            }
        }
    }
    TrayIcon::rgba(44, 44, pixels).template(cfg!(target_os = "macos"))
}

fn tray(handle: AppHandle<Dashboard>) -> Option<Tray> {
    let spec = TraySpec::new(ID, "Perto", tray_icon())
        .tooltip("Perto")
        .menu(Menu::Simulation.items());
    Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token: Some(token) } => handle.activate(token),
        TrayEvent::Activate { .. } => handle.open(),
        TrayEvent::Menu(id) if id == "open" => match Tray::take_activation_token() {
            Some(token) => handle.activate(token),
            None => handle.open(),
        },
        TrayEvent::Menu(id) if id == "quit" => handle.quit(),
        TrayEvent::Menu(id) => handle.update(move |s, tx| {
            if let Some(action) = Menu::from_live(s.live.as_ref()).action(&id) {
                s.act(action, tx);
            }
        }),
        TrayEvent::HostChanged(shown) => handle.update(move |s, _| s.desktop.visible = Some(shown)),
        _ => {}
    })
    .ok()
}

impl Dashboard {
    pub(super) fn connect(&mut self, handle: AppHandle<Self>) {
        self.handle = Some(handle.clone());
        self.desktop.tray = tray(handle);
        self.desktop.visible = self.desktop.tray.as_ref().and_then(Tray::host_shown);
        if self.prefs.options.notifications {
            self.desktop.notify_error = rune_notify::register(&Identity::new(ID, "Perto")).is_err();
        }
        self.history_timer();
    }

    pub(super) fn ready(&mut self) {
        self.login(None);
        if self.prefs.options.notifications && !self.desktop.notify_error {
            self.check_notifications(false);
        }
    }

    pub(super) fn update_tray(&mut self) {
        let next = Menu::from_live(self.live.as_ref());
        if let Some(tray) = &self.desktop.tray
            && self.desktop.menu != Some(next)
        {
            tray.set_menu(next.items());
            self.desktop.menu = Some(next);
        }
    }

    pub(super) fn history_timer(&mut self) {
        if !self.prefs.options.history {
            self.desktop.timer = None;
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.desktop.timer.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        if rune::task::spawn("perto history expiry", move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                rx.recv_timeout(Duration::from_secs(60))
            {
                handle.update_if(|s, _| {
                    s.prefs.options.history
                        && s.history.expire(s.prefs.options.retention, activity::now())
                });
            }
        })
        .is_ok()
        {
            self.desktop.timer = Some(tx);
        }
    }

    pub(super) fn login(&mut self, target: Option<bool>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if self.desktop.busy || (target.is_some() && self.storage != Storage::Ready) {
            return;
        }
        self.desktop.busy = true;
        self.desktop.login_error = false;
        if rune::task::spawn("perto login item", move || {
            let result = match target {
                Some(enable) => rune::set_login_item(enable),
                None => Ok(rune::login_item_status()),
            };
            handle.update(move |s, _| {
                s.desktop.busy = false;
                match result {
                    Ok(status) => s.desktop.login = Some(status),
                    Err(_) => s.desktop.login_error = true,
                }
            });
        })
        .is_err()
        {
            self.desktop.busy = false;
            self.desktop.login_error = true;
        }
    }

    pub(super) fn check_notifications(&mut self, prompt: bool) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.desktop.revision = self.desktop.revision.wrapping_add(1);
        let revision = self.desktop.revision;
        self.desktop.permission = None;
        self.desktop.notify_error = false;
        if !self.prefs.options.notifications {
            rune_notify::remove(&[NOTIFICATION]);
            return;
        }
        if prompt && rune_notify::register(&Identity::new(ID, "Perto")).is_err() {
            self.desktop.notify_error = true;
            return;
        }
        let answer = move |permission| {
            handle.update_if(move |s, _| {
                if s.desktop.revision != revision || !s.prefs.options.notifications {
                    return false;
                }
                s.desktop.permission = Some(permission);
                true
            });
        };
        if rune::task::spawn("perto notifications", move || {
            if prompt {
                rune_notify::request_permission(answer);
            } else {
                rune_notify::permission(answer);
            }
        })
        .is_err()
        {
            self.desktop.notify_error = true;
        }
    }

    pub(super) fn record(&mut self, event: Event) {
        let options = self.prefs.options;
        if self.storage != Storage::Ready {
            return;
        }
        self.history.push(options, event, activity::now());
        if options.notifications
            && self.handle.is_some()
            && self.desktop.permission.is_some_and(|p| p.is_allowed())
            && let Some(message) = event.notification()
        {
            let alert = Notification::new(NOTIFICATION, "Perto").body(message);
            self.desktop.notify_error = !rune_notify::post(&alert);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_commands_only_affect_an_existing_monitor_in_the_expected_state() {
        assert!(Menu::Simulation.action("pause").is_none());
        assert!(Menu::Scanning.action("resume").is_none());
        assert!(Menu::Monitoring(false).action("arm").is_none());
        assert!(Menu::Monitoring(false).action("resume").is_none());
        assert!(matches!(
            Menu::Monitoring(false).action("pause"),
            Some(Intent::Live(Command::Pause(true)))
        ));
        assert!(matches!(
            Menu::Monitoring(true).action("resume"),
            Some(Intent::Live(Command::Pause(false)))
        ));
        assert!(matches!(
            Menu::Scanning.action("stop"),
            Some(Intent::Simulation)
        ));
    }
}
