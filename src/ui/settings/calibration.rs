use super::*;
use perto::{
    rules::Rules,
    signal::{Calibration, Position, SAMPLES, Step, WALK_SECONDS},
};

pub(super) fn view(s: &Dashboard, p: Style) -> El {
    let rules = s.rules();
    let mut pane = col().gap(15.);
    let (name, calibration, level) = if let Some(live) = &s.live {
        let Some(device) = &live.selected else {
            return pane
                .child(p.help("Selecione um aparelho estável para iniciar a calibração."))
                .child(p.button(
                    "pick",
                    "Escolher aparelho",
                    Some(&icons::BLUETOOTH),
                    Kind::Secondary,
                    Intent::Section(Section::Device),
                ));
        };
        (device.name.as_str(), &live.calibration, live.rssi)
    } else {
        (
            s.prefs.example.name(),
            &s.calibration,
            s.sim.displayed_rssi(),
        )
    };
    let (near, far) = calibration.progress();
    let guided = calibration.step().is_some_and(Step::running);
    let unavailable = s.paused()
        || s.live
            .as_ref()
            .is_some_and(|l| matches!(l.mode, Mode::Unavailable(_)));
    pane = pane
        .child(
            row()
                .center_y()
                .gap(10.)
                .child(p.tile(&icons::SIGNAL, Tone::Accent, 36.))
                .child(label_text(name, 16., p.ink).grow(1.).truncate())
                .child(label_text(
                    &level.map_or("Sem leitura".into(), dbm),
                    14.,
                    p.accent,
                )),
        )
        .child(guide(p, calibration, s.live.is_some(), unavailable));
    let mut samples = p.card().px(16.);
    for (id, position, title, progress) in [
        ("measure-desk", Position::Desk, "Na mesa", near),
        (
            "measure-away",
            Position::Away,
            "Fora da área de trabalho",
            far,
        ),
    ] {
        let busy = calibration.capturing() == Some(position);
        let finished = progress == SAMPLES;
        let name = if busy {
            "Medindo…"
        } else if finished {
            "Refazer"
        } else {
            "Medir"
        };
        let disabled =
            unavailable || guided || busy || (position == Position::Away && near < SAMPLES);
        let mut detail = col().grow(1.).gap(4.).child(label_text(title, 14., p.ink));
        if let Some((low, high)) = calibration.central_range(position) {
            let range = format!("Faixa central · {} a {}", dbm(low), dbm(high));
            detail = detail.child(copy(&range, 12.5, p.soft).key("range"));
        }
        let mut item = row()
            .h(66.)
            .gap(14.)
            .center_y()
            .child(detail)
            .child(copy(
                &format!("{progress}/{SAMPLES} leituras"),
                12.5,
                if finished { p.green } else { p.soft },
            ))
            .child(
                enabled(
                    p.button(id, name, None, Kind::Secondary, Intent::Measure(position)),
                    !disabled,
                )
                .label(format!("{name} · {title}"))
                .w(112.),
            );
        if position == Position::Desk {
            item = item.border_sides([0., 0., 1., 0.], p.line);
        }
        samples = samples.child(item);
    }
    pane = pane.child(samples);
    if calibration.interrupted() {
        pane = pane.child(
            copy(
                "Coleta interrompida. Confira o sinal e repita a medição incompleta.",
                13.,
                p.amber,
            )
            .key("measurement-interrupted")
            .w_full()
            .wrap()
            .role("status"),
        );
    }
    if calibration.complete() {
        let (message, color) = if calibration.thresholds().is_none() {
            (
                "Baixa confiança. Os sinais se sobrepõem. Meça de novo nas duas posições.",
                p.amber,
            )
        } else if !calibration.accepts(rules) {
            (
                "Os limites estão fora das medições. Ajuste-os ou refaça a calibração.",
                p.amber,
            )
        } else {
            (
                "Medições concluídas. Os limites separam os dois ambientes.",
                p.green,
            )
        };
        pane = pane.child(
            copy(message, 13., color)
                .key("measurement-result")
                .w_full()
                .wrap()
                .role("status"),
        );
    }
    let gauge = row()
        .gap(3.)
        .h(7.)
        .w_full()
        .child(
            el().radius(5.)
                .grow((rules.far_dbm - Rules::MIN_DBM + 1) as f32)
                .fill(p.amber),
        )
        .child(
            el().radius(5.)
                .grow((rules.near_dbm - rules.far_dbm) as f32)
                .fill(p.stroke),
        )
        .child(
            el().radius(5.)
                .grow((Rules::MAX_DBM - rules.near_dbm + 1) as f32)
                .fill(p.green),
        );
    let tip = "Mantenha ao menos 6 dB entre os limites. Na faixa intermediária, a contagem para. \
               Paredes e interferências mudam o sinal.";
    let limits = row()
        .gap(12.)
        .child(rules::stepper(p, rules, rules::Field::Far))
        .child(rules::stepper(p, rules, rules::Field::Near));
    pane = pane
        .child(
            col()
                .gap(9.)
                .child(p.heading("Limites de proximidade"))
                .child(gauge)
                .child(limits),
        )
        .child(p.help(tip));
    if let Some(live) = &s.live {
        pane = pane.child(consent(live, p));
    }
    pane.child(footer(
        s,
        p,
        "Ajustar regras",
        Intent::Section(Section::Rules),
    ))
}

pub(super) fn consent(live: &Snapshot, p: Style) -> El {
    if let Mode::Unavailable(failure) = live.mode {
        return p.help(failure.message()).role("status");
    }
    if let Some(reason) = live.limitation {
        return p.help(reason.message()).role("status");
    }
    if misfit(live)
        && let Some(text) = fit(live)
    {
        return p.help(text).role("status");
    }
    let active = live.mode == Mode::Armed;
    let text = if active {
        "O sistema pode bloquear esta sessão. Minimizar mantém o monitoramento. Fechar o Perto encerra a detecção."
    } else if live.ready {
        "Ao ativar, o Perto solicitará o bloqueio real se você se afastar ou perder o sinal. Para voltar, autentique-se no sistema."
    } else {
        "Para ativar, conclua as duas medições e mantenha o aparelho perto da mesa. Observe as decisões antes de confirmar."
    };
    let (label, action) = if active {
        ("Desativar bloqueio", Command::Disarm)
    } else {
        ("Ativar bloqueio real", Command::Arm)
    };
    p.card()
        .padding(14.)
        .gap(12.)
        .child(copy(text, 13., p.soft).w_full().wrap())
        .child(
            enabled(
                p.button(
                    "arm",
                    label,
                    Some(&icons::LOCK),
                    Kind::Primary,
                    Intent::Live(action),
                ),
                active || live.ready,
            )
            .self_start(),
        )
}

fn guide(p: Style, calibration: &Calibration, live: bool, unavailable: bool) -> El {
    let step = calibration.step();
    let (headline, text) = match step {
        Some(Step::Desk) => (
            "1 de 3 · Na mesa",
            "Fique na posição habitual até reunir sete leituras.".to_owned(),
        ),
        Some(Step::Walk(seconds)) => (
            "2 de 3 · Afaste-se",
            if live {
                format!(
                    "A coleta começa em {seconds} s. Leve o aparelho até o ponto de saída e aguarde lá."
                )
            } else {
                "No modo real, você tem tempo para se afastar antes da segunda coleta.".to_owned()
            },
        ),
        Some(Step::Away) => (
            "2 de 3 · Fora da mesa",
            "Fique no ponto de saída até concluir as sete leituras.".to_owned(),
        ),
        Some(Step::Return) => (
            "3 de 3 · Volte à mesa",
            "Aguarde o sinal se estabilizar perto do computador.".to_owned(),
        ),
        Some(Step::Done) => (
            "Calibração concluída",
            if live {
                "Presença confirmada. Confira a previsão antes de ativar o bloqueio."
            } else {
                "O retorno foi simulado. Confira os limites e teste as regras."
            }
            .to_owned(),
        ),
        Some(Step::Retry) => (
            "Refaça a calibração",
            "Escolha um ponto de saída com sinal mais fraco, ainda visível.".to_owned(),
        ),
        None => (
            "Calibração guiada",
            if live {
                format!(
                    "Comece na mesa. Após sete leituras, você terá {WALK_SECONDS} s para se afastar. A segunda medição começa sozinha."
                )
            } else {
                "Simule a saída e a volta ou meça as duas posições abaixo.".to_owned()
            },
        ),
    };
    let running = step.is_some_and(Step::running);
    let (id, label, action) = match (live, step) {
        (false, Some(Step::Walk(_))) => ("guide-leave", "Simular saída", Intent::Guide),
        (false, Some(Step::Return)) => ("guide-return", "Simular volta", Intent::Guide),
        _ if running => ("guide-stop", "Cancelar guia", Intent::CancelGuide),
        (_, Some(_)) => ("guide-start", "Refazer guia", Intent::Guide),
        _ => ("guide-start", "Iniciar guia", Intent::Guide),
    };
    let mut buttons = row().gap(8.).center_y();
    if running && !live {
        buttons = buttons.child(p.button(
            "guide-stop",
            "Cancelar",
            None,
            Kind::Link,
            Intent::CancelGuide,
        ));
    }
    buttons = buttons.child(enabled(
        p.button(
            id,
            label,
            None,
            if live && running {
                Kind::Secondary
            } else {
                Kind::Primary
            },
            action,
        ),
        running || !unavailable,
    ));
    let guidance = col()
        .grow(1.)
        .gap(4.)
        .role("status")
        .child(label_text(headline, 14., p.accent))
        .child(copy(&text, 13., p.soft).w_full().wrap());
    row()
        .key("guided-calibration")
        .fill(p.hero)
        .padding(15.)
        .radius(14.)
        .gap(16.)
        .center_y()
        .child(guidance)
        .child(buttons)
}
