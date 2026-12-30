//! No live controller, worker or platform entry points are passed into this screen.
use super::{
    home, icons,
    state::{Intent, Section},
    style::*,
};
use perto::{
    policy::Phase,
    rules::ReturnMode,
    session::Boundary,
    simulator::{Action, Level, Simulator},
};
use rune::{Color, El, col, el, row};

pub(super) fn view(sim: &Simulator, p: Style, armed: bool, observing: bool) -> El {
    let policy = sim.policy();
    let mut pane = col().w_full().gap(17.).child(p.title(
        "Testar regras",
        p.button(
            "edit-test",
            "Editar regras",
            Some(&icons::SETTINGS),
            Kind::Secondary,
            Intent::Section(Section::Rules),
        ),
    ));
    if armed {
        let warning = "Teste isolado. O monitoramento real continua ativo em segundo plano. \
                       Para pausá-lo, use Início.";
        pane = pane.child(p.help(warning).key("live-warning"));
    }
    pane = pane.child(hero(sim, p, observing));
    let mut clock = row()
        .center_y()
        .gap(7.)
        .child(glyph(&icons::TIME, 17., p.accent))
        .child(
            label_text(
                &format!("Tempo virtual · {}", elapsed(sim.now())),
                13.,
                p.ink,
            )
            .grow(1.),
        );
    for (label, seconds) in [
        ("+1 s", 1),
        ("+10 s", 10),
        ("+30 min", 1800),
        ("+8 h", 28_800),
    ] {
        clock = clock.child(
            p.button(
                &format!("advance-{seconds}"),
                label,
                None,
                Kind::Secondary,
                Intent::Simulate(Action::Advance(seconds)),
            )
            .label(format!("Avançar {label}"))
            .h(33.)
            .px(10.),
        );
    }
    let mut events = col().gap(8.);
    let buttons = [
        (
            "away",
            "Afastar aparelho",
            &icons::OUT,
            Action::Move(Level::Away),
        ),
        (
            "desk",
            "Trazer de volta",
            &icons::IN,
            Action::Move(Level::Desk),
        ),
        (
            "lost",
            "Perder sinal",
            &icons::OFF,
            Action::Move(Level::Lost),
        ),
        (
            "middle",
            "Sinal intermediário",
            &icons::SIGNAL,
            Action::Move(Level::Middle),
        ),
        (
            "manual",
            "Bloqueio manual",
            &icons::LOCK,
            Action::Reset(Boundary::ManualLock),
        ),
        (
            "sleep",
            "Suspender por 5 min",
            &icons::MOON,
            Action::Sleep(300),
        ),
        (
            "idle",
            "Inatividade",
            &icons::TIME,
            Action::Reset(Boundary::Inactivity),
        ),
        (
            "hibernate",
            "Hibernar",
            &icons::SCREEN,
            Action::Reset(Boundary::Hibernate),
        ),
        (
            "logout",
            "Sair da conta",
            &icons::OUT,
            Action::Reset(Boundary::Logout),
        ),
        (
            "boot",
            "Primeiro acesso",
            &icons::KEY,
            Action::Reset(Boundary::Boot),
        ),
        (
            "radio-off",
            "Desligar rádio",
            &icons::BLUETOOTH,
            Action::RadioOff,
        ),
        (
            "restart",
            "Reiniciar monitor",
            &icons::RESTART,
            Action::Reset(Boundary::Restart),
        ),
    ];
    for pair in buttons.chunks(2) {
        let mut line = row().gap(10.);
        for &(id, name, shape, action) in pair {
            line = line.child(
                p.button(
                    id,
                    name,
                    Some(shape),
                    Kind::Secondary,
                    Intent::Simulate(action),
                )
                .grow(1.)
                .h(40.)
                .justify_start(),
            );
        }
        events = events.child(line);
    }
    if matches!(policy.phase(), Phase::Locked | Phase::Returning) {
        events = events.child(p.button(
            "manual-password",
            "Simular autenticação por senha",
            Some(&icons::KEY),
            Kind::Secondary,
            Intent::Simulate(Action::Authenticate),
        ));
    }
    let mut history = col()
        .key("test-history")
        .gap(2.)
        .child(p.heading("Histórico do teste"));
    for entry in policy.history() {
        history = history.child(home::event(*entry, p));
    }
    let pause = p.toggle(
        "sim-pause",
        "Monitorar no teste",
        !policy.paused(),
        Intent::Simulate(Action::Pause(!policy.paused())),
    );
    let heading = row()
        .justify_between()
        .center_y()
        .child(p.heading("Simular um evento"))
        .child(pause);
    let tip = "A simulação usa um relógio virtual e não acessa o Bluetooth nem bloqueia o computador. \
               O histórico fica apenas na memória.";
    pane.child(clock)
        .child(col().gap(6.).child(heading).child(events))
        .child(p.help(tip))
        .child(history)
}

fn hero(sim: &Simulator, p: Style, observing: bool) -> El {
    let policy = sim.policy();
    let phase = policy.phase();
    let rules = policy.rules();
    let level = match sim.level() {
        Level::Desk => "Na mesa",
        Level::Away => "Afastado",
        Level::Middle => "Em transição",
        Level::Lost => "Sem sinal",
    };
    let (badge, tone) = if policy.fault().is_some() {
        ("Indisponível".into(), Tone::Amber)
    } else if policy.paused() {
        ("Pausado".into(), Tone::Amber)
    } else {
        (
            sim.displayed_rssi()
                .map_or(level.into(), |v| format!("{level} · {}", dbm(v))),
            if sim.level() == Level::Desk {
                Tone::Green
            } else {
                Tone::Amber
            },
        )
    };
    let remaining = policy.remaining().unwrap_or_default().as_secs() as u32;
    let uncalibrated = match (sim.level(), sim.displayed_rssi()) {
        (Level::Desk, Some(v)) => v < rules.near_dbm,
        (Level::Away, Some(v)) => v > rules.far_dbm,
        _ => false,
    };
    let description = if let Some(failure) = policy.fault() {
        failure.message().into()
    } else if policy.paused() {
        "Retome o monitoramento para simular eventos de proximidade.".into()
    } else if uncalibrated && matches!(phase, Phase::Open | Phase::Locked) {
        "O sinal não atinge o limite configurado. Confira a calibração.".into()
    } else {
        match phase {
            Phase::AwaitKey if rules.mode == ReturnMode::Any => {
                "Pressione uma nova tecla com esta janela em foco.".into()
            }
            Phase::AwaitKey => format!(
                "Pressione {} nesta janela para reabrir a sessão simulada.",
                rules.shortcut.map_or("a tecla escolhida", |k| k.title())
            ),
            Phase::Returning | Phase::Leaving => {
                format!("{} Restam {remaining} s.", policy.history()[0].reason)
            }
            _ => policy.history()[0].reason.into(),
        }
    };
    let (id, label, action) = if policy.fault().is_some() {
        (
            "resolve",
            "Reiniciar monitor".into(),
            Action::Reset(Boundary::Restart),
        )
    } else if policy.paused() {
        ("resume", "Retomar teste".into(), Action::Pause(false))
    } else {
        match phase {
            Phase::Open if policy.present() => {
                ("move", "Afastar aparelho".into(), Action::Move(Level::Away))
            }
            Phase::Open if sim.level() == Level::Desk => (
                "wait",
                "Confirmar presença".into(),
                Action::Advance(u32::from(rules.return_seconds) + 1),
            ),
            Phase::Open | Phase::Locked => {
                ("bring", "Trazer de volta".into(), Action::Move(Level::Desk))
            }
            Phase::Leaving | Phase::Returning => (
                "wait",
                format!("Avançar {remaining} s"),
                Action::Advance(remaining),
            ),
            _ => (
                "password",
                "Simular autenticação por senha".into(),
                Action::Authenticate,
            ),
        }
    };
    let (id, label, intent) = if uncalibrated
        && matches!(phase, Phase::Open | Phase::Locked)
        && policy.fault().is_none()
        && !policy.paused()
        && !observing
    {
        (
            "check-limits",
            "Revisar limites".into(),
            Intent::Section(Section::Calibration),
        )
    } else {
        (id, label, Intent::Simulate(action))
    };
    let h = 201.;
    let cx = p.width - if p.compact { 110. } else { 137. };
    let screen = if matches!(phase, Phase::Open | Phase::Leaving) {
        &icons::TICK
    } else {
        &icons::LOCK
    };
    let laptop = col()
        .gap(0.)
        .center_y()
        .absolute(cx - 86., 51.)
        .child(
            el().size(154., 95.)
                .radius(11.)
                .padding(5.)
                .fill(Color::srgb(0x303855))
                .shadow(7., 17., Color::srgb(0x172062).alpha(0.16))
                .child(
                    el().w_full()
                        .h_full()
                        .radius(7.)
                        .center()
                        .linear_gradient(
                            2.25,
                            [(0., Color::srgb(0x303488)), (1., Color::srgb(0x7786ff))],
                        )
                        .child(glyph(screen, 33., Color::WHITE)),
                ),
        )
        .child(el().size(172., 6.).radius(3.).fill(Color::srgb(0x586286)));
    row()
        .w_full()
        .h(h)
        .center_y()
        .px(24.)
        .radius(16.)
        .clip_rounded(16.)
        .fill(p.hero)
        .child(
            glyph(&icons::WAVES, 393., p.wave)
                .key("proximity-waves")
                .opacity(0.61)
                .absolute(cx - 196.5, -96.),
        )
        .child(laptop)
        .child(
            col()
                .gap(7.)
                .w(cx - 130.)
                .child(
                    row()
                        .center_y()
                        .gap(7.)
                        .child(p.badge(&badge, tone))
                        .child(p.badge("Simulação", Tone::Accent)),
                )
                .child(
                    label_text(phase.title(), 22., p.ink)
                        .key("test-phase")
                        .role("status"),
                )
                .child(copy(&description, 13.5, p.soft).w_full().wrap())
                .child(
                    p.button(
                        id,
                        &label,
                        Some(if id == "password" {
                            &icons::KEY
                        } else {
                            &icons::PLAY
                        }),
                        if phase == Phase::AwaitKey {
                            Kind::Secondary
                        } else {
                            Kind::Primary
                        },
                        intent,
                    )
                    .mt(5.)
                    .self_start(),
                ),
        )
}
