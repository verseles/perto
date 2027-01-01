mod calibration;
mod options;
mod rules;

use super::{icons, state::*, style::*};
use perto::{
    monitor::{Command, Mode, Snapshot},
    preferences::Example,
};
use rune::{Color, El, col, el, row};
use std::collections::HashSet;

pub(super) fn view(s: &Dashboard, p: Style) -> El {
    let mut tabs = row().gap(5.).padding(4.).radius(12.).fill(p.low);
    for (id, title, shape, section) in [
        (
            "section-device",
            "Aparelho",
            &icons::BLUETOOTH,
            Section::Device,
        ),
        (
            "section-calibration",
            "Calibração",
            &icons::RADIO,
            Section::Calibration,
        ),
        ("section-rules", "Regras", &icons::SETTINGS, Section::Rules),
        (
            "section-options",
            "Opções",
            &icons::OPTIONS,
            Section::Options,
        ),
    ] {
        let selected =
            s.section == section || (s.section == Section::Activity && section == Section::Options);
        let ink = if selected { p.accent } else { p.soft };
        tabs = tabs.child(
            control(row(), id, title, Intent::Section(section))
                .grow(1.)
                .h(if p.large { 44. } else { 35. })
                .radius(9.)
                .center()
                .gap(8.)
                .checked(selected)
                .fill(if selected { p.tab } else { Color::TRANSPARENT })
                .hover(if selected { p.tab } else { p.hover })
                .child(glyph(shape, 16., ink))
                .child(label_text(title, 13., ink)),
        );
    }
    let title = if s.prefs.configured {
        "Configuração"
    } else {
        "Primeiro uso"
    };
    let tone = match s.live.as_ref().map(|l| l.mode) {
        Some(Mode::Armed | Mode::Unavailable(_)) => Tone::Amber,
        Some(Mode::Reading) => Tone::Green,
        None => Tone::Accent,
    };
    let body = match s.section {
        Section::Device => device(s, p).key("devices-pane"),
        Section::Calibration => calibration::view(s, p).key("calibration-pane"),
        Section::Rules => rules::view(s, p).key("rules-pane"),
        Section::Options => options::view(s, p).key("options-pane"),
        Section::Activity => options::activity(s, p).key("activity-pane"),
    };
    let mut page = col()
        .w_full()
        .gap(17.)
        .child(
            p.title(
                title,
                row()
                    .center_y()
                    .gap(10.)
                    .child(p.badge(s.mode(), tone).self_center())
                    .child(p.button(
                        "try-settings",
                        "Testar regras",
                        Some(&icons::PLAY),
                        Kind::Secondary,
                        Intent::Page(Page::Test),
                    )),
            ),
        )
        .child(tabs);
    if s.section != Section::Device
        && let Some(live) = &s.live
        && matches!(live.mode, Mode::Unavailable(_))
    {
        page = page.child(p.help(live.message));
    }
    page.child(body)
}

fn device(s: &Dashboard, p: Style) -> El {
    let mut pane = col().gap(15.);
    if let Some(live) = &s.live {
        return pane.child(observation(live, p).key("observation"));
    }
    let intro =
        "Escolha um exemplo para calibrar o sinal e testar as regras sem acessar o Bluetooth.";
    pane = pane.child(
        col()
            .gap(5.)
            .child(p.heading("O que você leva ao sair da mesa?"))
            .child(copy(intro, 13.5, p.soft).w_full().wrap()),
    );
    for (example, id, shape, detail) in [
        (
            Example::Watch,
            "device-watch",
            &icons::WATCH_OUTLINE,
            "−48 dBm · Relógio simulado",
        ),
        (
            Example::Phone,
            "device-phone",
            &icons::PHONE_OUTLINE,
            "−53 dBm · Celular simulado",
        ),
    ] {
        let selected = s.prefs.example == example;
        let button = control(row(), id, example.name(), Intent::Example(example))
            .role("radio")
            .checked(selected)
            .h(76.)
            .px(17.)
            .center_y()
            .gap(14.)
            .radius(14.)
            .fill(if selected { p.hero } else { p.raised })
            .border(1., if selected { p.accent } else { p.line })
            .hover_border(p.accent)
            .child(p.tile(shape, Tone::Accent, 40.))
            .child(
                col()
                    .grow(1.)
                    .gap(4.)
                    .child(label_text(example.name(), 14., p.ink))
                    .child(copy(detail, 13., p.soft)),
            )
            .child(radio(p, selected));
        pane = pane.child(button);
    }
    let tip = "No teste, simule a autenticação por senha e depois afaste o aparelho. \
               A tela real permanece como está.";
    pane = pane.child(p.help(tip));
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let platform = row()
        .center_y()
        .gap(10.)
        .child(
            copy(
                if cfg!(windows) {
                    "Windows x64 · Observe primeiro. Somente o bloqueio pode ser ativado."
                } else if cfg!(target_os = "macos") {
                    "macOS · Autorize o Bluetooth no Perto.app. Somente leitura e calibração."
                } else {
                    "Linux · Bluetooth pelo BlueZ. O bloqueio requer logind e GNOME ou KDE."
                },
                13.,
                p.soft,
            )
            .grow(1.)
            .wrap(),
        )
        .child(enabled(
            p.button(
                "observe",
                "Observar Bluetooth",
                Some(&icons::BLUETOOTH),
                Kind::Secondary,
                Intent::Observe,
            ),
            s.handle.is_some() && s.storage == Storage::Ready,
        ));
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let platform = {
        let support = "Sem monitor compatível neste sistema. Use a simulação.";
        row()
            .gap(10.)
            .center_y()
            .child(p.badge("Indisponível", Tone::Amber).self_center())
            .child(copy(support, 13., p.soft).grow(1.).wrap())
    };
    pane.child(platform).child(footer(
        s,
        p,
        "Calibrar sinal",
        Intent::Section(Section::Calibration),
    ))
}

fn observation(live: &Snapshot, p: Style) -> El {
    let (heading, discovery) = if cfg!(target_os = "macos") {
        (
            "Aparelhos próximos",
            "O macOS identifica anúncios repetidos pelo identificador local do aparelho. O número vale só para esta observação. O nome não comprova identidade.",
        )
    } else {
        (
            "Aparelhos pareados",
            "Só aparecem aparelhos com anúncios BLE contínuos e endereço público estável. Endereços privados rotativos não são aceitos. O nome não comprova identidade.",
        )
    };
    let mut list = col()
        .gap(13.)
        .child(p.heading(heading))
        .child(copy(discovery, 13., p.soft).w_full().wrap())
        .child(p.help(live.message));
    if let Some(reason) = live.limitation.filter(|_| live.selected.is_none()) {
        list = list.child(p.help(reason.message()).key("limited").role("status"));
    }
    if live.devices.is_empty() && live.selected.is_none() && live.mode == Mode::Reading {
        list = list.child(
            copy(
                "Sem aparelho compatível por enquanto. Continue na simulação se nenhum aparecer.",
                13.,
                p.soft,
            )
            .key("no-devices")
            .w_full()
            .wrap(),
        );
    }
    // Keep a separate non-truncating identifier, even for long or right-to-left names.
    let mut seen = HashSet::new();
    let mut ambiguous = HashSet::new();
    for device in &live.devices {
        let suffix = device.id & 0xff_ffff;
        if !seen.insert(suffix) {
            ambiguous.insert(suffix);
        }
    }
    for device in &live.devices {
        let selected = live.selected.as_ref() == Some(device);
        let suffix = device.id & 0xff_ffff;
        let reference = if cfg!(target_os = "macos") {
            format!("nº {}", device.id)
        } else if ambiguous.contains(&suffix) {
            format!("{:012X}", device.id)
        } else {
            format!("{suffix:06X}")
        };
        let name = format!("{} · {reference}", device.name);
        list = list.child(
            enabled(
                control(
                    row(),
                    &format!("ble-{}", device.id),
                    &name,
                    Intent::Live(Command::Select(device.id)),
                ),
                live.phase != perto::policy::Phase::Pending,
            )
            .role("radio")
            .checked(selected)
            .h(60.)
            .center_y()
            .px(14.)
            .gap(12.)
            .radius(12.)
            .fill(if selected { p.hero } else { p.raised })
            .border(1., if selected { p.accent } else { p.line })
            .hover_border(p.accent)
            .child(glyph(&icons::BLUETOOTH, 18., p.accent))
            .child(label_text(&device.name, 14., p.ink).grow(1.).truncate())
            .child(label_text(&reference, 13., p.soft).key(format!("reference-{}", device.id)))
            .child(radio(p, selected)),
        );
    }
    if live.selected.is_some() && !matches!(live.mode, Mode::Unavailable(_)) {
        list = list.child(calibration::consent(live, p).key("device-consent"));
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if matches!(live.mode, Mode::Unavailable(_)) {
        list = list.child(p.button(
            "retry",
            "Nova observação",
            Some(&icons::RESTART),
            Kind::Secondary,
            Intent::Observe,
        ));
    }
    list.child(
        row()
            .justify_between()
            .center_y()
            .child(p.button(
                "simulation",
                "Voltar à simulação",
                Some(&icons::TEST),
                Kind::Link,
                Intent::Simulation,
            ))
            .child(enabled(
                p.button(
                    "to-calibration",
                    "Calibrar sinal",
                    Some(&icons::NEXT),
                    Kind::Primary,
                    Intent::Section(Section::Calibration),
                ),
                live.selected.is_some() && !matches!(live.mode, Mode::Unavailable(_)),
            )),
    )
}

fn radio(p: Style, selected: bool) -> El {
    let circle = el()
        .size(18., 18.)
        .radius(9.)
        .center()
        .border(1.5, if selected { p.accent } else { p.soft });
    if selected {
        circle.child(el().size(10., 10.).radius(5.).fill(p.accent))
    } else {
        circle
    }
}

fn footer(s: &Dashboard, p: Style, label: &str, action: Intent) -> El {
    let storage = if s.storage == Storage::Ready {
        "As preferências são salvas neste computador."
    } else {
        "Alterações temporárias nesta sessão."
    };
    row()
        .center_y()
        .justify_between()
        .pt(6.)
        .child(copy(storage, 12., p.soft))
        .child(p.button("next", label, Some(&icons::NEXT), Kind::Primary, action))
}
