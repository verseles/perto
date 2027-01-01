mod desktop;
mod home;
mod icons;
mod settings;
mod state;
mod style;
mod test;
#[cfg(test)]
mod tests;

use self::{state::*, style::*};
use perto::{monitor::Mode, preferences::Example, simulator::Action};
use rune::{App, AppSpec, Color, ColorScheme, Cx, El, Env, ScrollSpec, Tx, col, el, row};

const SIZE: (f32, f32) = (1024., 720.);
const MIN: (f32, f32) = (640., 520.);

fn app() -> App<Dashboard> {
    App::new(AppSpec {
        min_size: Some(MIN),
        scenes: &[
            ("inicio", Dashboard::scene_home),
            ("regras", Dashboard::scene_rules),
            ("teste", Dashboard::scene_test),
            ("guia", |s| {
                s.scene_rules();
                s.section = Section::Calibration;
                for _ in 0..3 {
                    perto::simulator::guide(&mut s.calibration, s.prefs.example);
                }
                let t = s.calibration.thresholds().unwrap();
                s.prefs.rules.near_dbm = t.near;
                s.prefs.rules.far_dbm = t.far;
                s.sim.act(Action::Configure(s.prefs.rules));
            }),
            ("opcoes", |s| {
                s.scene_rules();
                s.section = Section::Options;
            }),
            ("acessibilidade", |s| {
                s.scene_rules();
                s.section = Section::Options;
                s.prefs.options.high_contrast = true;
                s.prefs.options.large_controls = true;
                s.prefs.options.reduce_motion = true;
                s.prefs.options.history = true;
            }),
            // Synthetic layout fixture. Like every scene, isolated from the live worker.
            ("observacao", |s| {
                use perto::{
                    monitor::{Device, Snapshot},
                    session::Limitation,
                };
                *s = Dashboard::isolated();
                let mut live = Snapshot::new(s.rules());
                live.limitation = if cfg!(target_os = "macos") {
                    Some(Limitation::MacSession)
                } else if cfg!(target_os = "linux") {
                    Some(Limitation::Logind)
                } else {
                    None
                };
                let ids = if cfg!(target_os = "macos") {
                    [1, 2]
                } else {
                    [0xAB00_0000_0010, 0xCD00_0000_0010]
                };
                for (id, level) in ids.into_iter().zip([-46, -71]) {
                    live.levels.insert(id, level);
                    live.devices.push(Device {
                        id,
                        name: "Exemplo de teste · Relógio com nome muito longo".into(),
                        ..Device::default()
                    });
                }
                s.live = Some(live);
            }),
            // Synthetic entries at a fixed time, in memory only.
            ("atividade", |s| {
                use perto::activity::Event;
                s.scene_rules();
                s.section = Section::Activity;
                s.prefs.options.history = true;
                for (i, event) in [
                    Event::Started,
                    Event::Selected,
                    Event::Calibrated,
                    Event::Armed,
                    Event::Weak,
                    Event::Requested,
                    Event::Confirmed,
                    Event::Opened,
                    Event::RadioFault,
                ]
                .into_iter()
                .enumerate()
                {
                    let at = 1_790_000_000 + i as i64 * 75;
                    s.history.push(s.prefs.options, event, at);
                }
            }),
            // An armed monitor as the home screen shows it. No worker exists here.
            ("ativo", |s| {
                use perto::{
                    monitor::{Device, Snapshot},
                    policy::Phase,
                };
                s.scene_home();
                let mut live = Snapshot::new(s.rules());
                live.mode = Mode::Armed;
                live.selected = Some(Device {
                    id: 1,
                    name: "Relógio de exemplo com nome longo".into(),
                    ..Device::default()
                });
                live.rssi = Some(-79);
                live.phase = Phase::Leaving;
                live.message = "Sinal fraco. Aguardando o tempo de saída.";
                live.countdown = Some(7);
                s.live = Some(live);
            }),
            ("primeiro-uso", |s| *s = Dashboard::isolated()),
            ("celular", |s| {
                s.scene_home();
                s.prefs.example = Example::Phone;
                s.sim.act(Action::Change(Example::Phone));
                s.sim.act(Action::Authenticate);
            }),
            ("calibracao", |s| {
                s.scene_rules();
                s.section = Section::Calibration;
            }),
        ],
        ..AppSpec::new("Perto", SIZE, Dashboard::isolated, view)
    })
    .color_scheme(ColorScheme::System)
    .on_key_capture(down)
    .on_key_up_capture(up)
}

#[cfg(not(target_os = "macos"))]
const ICON: &[u8] = include_bytes!("../../assets/icon.png");

pub fn run() {
    rune::set_app_id(desktop::ID);
    let app = app();
    // Tooling never reads/writes personal settings and never receives the live handle.
    if std::env::args_os().len() > 1 {
        app.run();
        return;
    }
    // The macOS bundle has its own icon. A plain one is not worth stopping for.
    #[cfg(not(target_os = "macos"))]
    let _ = rune::set_app_icon(ICON);
    let handle = app.handle();
    let mut state = Dashboard::load();
    state.connect(handle.clone());
    app.init(move || state)
        .on_ready(move |_| handle.update(|s, _| s.ready()))
        .run();
}

/// The packaged release can exercise its actual UI without enabling Rune CLI tooling.
pub fn smoke() {
    let mut rt = app().headless_runtime(SIZE, Env::new(false, 1.));
    rt.frame(0.);
    assert!(rt.find("device-watch").is_some());
    for (button, expected) in [
        ("nav-home", Page::Home),
        ("try", Page::Test),
        ("nav-settings", Page::Settings),
    ] {
        let (x, y) = rt.find(button).expect("navigation control");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1. / 60.);
        assert_eq!(rt.state.page, expected);
        assert!(rt.state.live.is_none());
    }
}

fn view(s: &Dashboard, cx: &mut Cx<Dashboard>) -> El {
    let (w, _) = cx.window_size();
    let options = s.prefs.options;
    let contrast = options.high_contrast || cx.system_increased_contrast();
    let reduced = options.reduce_motion || cx.system_reduced_motion();
    cx.reduced_motion(reduced);
    let p = Style::new(cx.system_dark(), w, options.large_controls, contrast);
    cx.focus_ring(if contrast { 3. } else { 2. }, 2., p.accent);
    let (id, body) = match s.page {
        Page::Home => ("home-scroll", home::view(s, p)),
        Page::Settings => ("settings-scroll", settings::view(s, p)),
        Page::Test => (
            "test-scroll",
            test::view(
                &s.sim,
                p,
                s.live
                    .as_ref()
                    .is_some_and(|l| l.mode == Mode::Armed && !l.paused),
                s.live.is_some(),
            ),
        ),
    };
    let mut content = col().w_full().max_w(910.).gap(14.);
    if s.storage != Storage::Ready {
        let warning = match (s.storage, cfg!(any(windows, target_os = "linux"))) {
            (Storage::Invalid, true) => {
                "Preferências inválidas. Restaure os padrões para permitir o bloqueio real."
            }
            (Storage::Invalid, false) => {
                "Preferências inválidas. Restaure os padrões para voltar a salvar."
            }
            (_, true) => "Não foi possível salvar. O bloqueio real está desativado.",
            (_, false) => "Não foi possível salvar. Verifique a pasta de preferências.",
        };
        content = content.child(
            row()
                .key("storage-warning")
                .center_y()
                .gap(10.)
                .padding(12.)
                .radius(10.)
                .fill(p.honey)
                .child(copy(warning, 13., p.amber).grow(1.).wrap())
                .child(p.button(
                    "restore",
                    "Restaurar padrões",
                    None,
                    Kind::Secondary,
                    Intent::Restore,
                )),
        );
    }
    let scroll = col()
        .key(id)
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .px(if p.compact { 22. } else { 36. })
        .py(if p.compact { 18. } else { 26. })
        .center_y()
        .child(content.child(body.key("screen-content")));
    let frame = if p.compact { col() } else { row() };
    frame
        .key("window")
        .role("window")
        .label("Perto")
        .w_full()
        .h_full()
        .fill(p.paper)
        .on_window_focus(|s: &mut Dashboard, focused, _: &mut Tx| s.focus(focused))
        .child(navigation(s, p))
        .child(scroll)
}

fn navigation(s: &Dashboard, p: Style) -> El {
    let brand = row()
        .center_y()
        .gap(11.)
        .px(if p.compact { 0. } else { 10. })
        .child(
            el().size(36., 36.)
                .center()
                .radius(11.)
                .linear_gradient(
                    2.2,
                    [(0., Color::srgb(0x7384ff)), (1., Color::srgb(0x3b45d5))],
                )
                .shadow(3., 8., p.fill.alpha(0.2))
                .child(glyph(&icons::RADIO, 23., Color::WHITE)),
        )
        .child(label_text("Perto", 21., p.ink));
    let mut nav = if p.compact {
        row()
            .w_full()
            .h(68.)
            .px(22.)
            .gap(6.)
            .center_y()
            .border_sides([0., 0., 1., 0.], p.line)
            .child(brand)
            .child(el().grow(1.))
    } else {
        col()
            .w(210.)
            .h_full()
            .px(14.)
            .py(28.)
            .gap(6.)
            .border_sides([0., 1., 0., 0.], p.line)
            .child(brand.mb(22.))
    };
    for (id, label, shape, page) in [
        ("nav-home", "Início", &icons::HOME, Page::Home),
        (
            "nav-settings",
            "Configuração",
            &icons::SETTINGS,
            Page::Settings,
        ),
        ("nav-test", "Teste", &icons::TEST, Page::Test),
    ] {
        let current = s.page == page;
        let color = if current { p.accent } else { p.soft };
        let item = control(row(), id, label, Intent::Page(page))
            .checked(current)
            .h(43.)
            .center_y()
            .radius(11.)
            .px(if p.compact { 12. } else { 15. })
            .gap(11.)
            .fill(if current { p.tint } else { Color::TRANSPARENT })
            .hover(if current { p.tint } else { p.hover })
            .press(p.line)
            .child(glyph(shape, 18., color))
            .child(if current {
                label_text(label, 14., color)
            } else {
                copy(label, 14., color)
            });
        nav = nav.child(item);
    }
    if !p.compact {
        let caption = if s.page == Page::Test {
            "Tempo virtual"
        } else if s.live.is_some() {
            if cfg!(windows) {
                "Windows · BLE"
            } else if cfg!(target_os = "macos") {
                "macOS · BLE"
            } else {
                "Linux · BLE"
            }
        } else {
            "Sem acesso ao rádio"
        };
        nav = nav.child(el().grow(1.)).child(
            row()
                .mx(6.)
                .pt(20.)
                .px(6.)
                .center_y()
                .gap(12.)
                .border_sides([1., 0., 0., 0.], p.line)
                .child(glyph(
                    if s.live.is_some() && s.page != Page::Test {
                        &icons::BLUETOOTH
                    } else {
                        &icons::TEST
                    },
                    19.,
                    p.accent,
                ))
                .child(
                    col()
                        .gap(3.)
                        .child(label_text(s.mode(), 13., p.ink))
                        .child(copy(caption, 11.5, p.soft)),
                ),
        );
    }
    nav.fill(p.side)
        .role("navigation")
        .label("Navegação do Perto")
}
