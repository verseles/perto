use super::*;
use perto::rules::{ReturnMode, Rules, Shortcut};

#[derive(Clone, Copy)]
pub(super) enum Field {
    Far,
    Near,
    Delay,
    Return,
    Absence,
    Validity,
}

impl Field {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Far => ("far", "Afastado até"),
            Self::Near => ("near", "Próximo a partir de"),
            Self::Delay => ("exit", "Bloquear após"),
            Self::Return => ("return", "Sinal estável na volta"),
            Self::Absence => ("absence", "Ausência máxima"),
            Self::Validity => ("validity", "Validade da senha"),
        }
    }

    fn value(self, r: Rules) -> String {
        match self {
            Self::Far => dbm(r.far_dbm),
            Self::Near => dbm(r.near_dbm),
            Self::Delay => format!("{} s", r.exit_seconds),
            Self::Return => format!("{} s", r.return_seconds),
            Self::Absence => format!("{} min", r.absence_minutes),
            Self::Validity => format!("{} h", r.validity_hours),
        }
    }

    fn adjust(self, mut r: Rules, delta: i16) -> Rules {
        match self {
            Self::Far => r.far_dbm += delta,
            Self::Near => r.near_dbm += delta,
            Self::Delay => r.exit_seconds = r.exit_seconds.saturating_add_signed(delta),
            Self::Return => r.return_seconds = r.return_seconds.saturating_add_signed(delta),
            Self::Absence => r.absence_minutes = r.absence_minutes.saturating_add_signed(delta),
            Self::Validity => r.validity_hours = r.validity_hours.saturating_add_signed(delta),
        }
        r
    }
}

pub(super) fn stepper(p: Style, r: Rules, field: Field) -> El {
    let (id, label) = field.label();
    let value = field.value(r);
    let step = |suffix: &str, title: &str, shape, delta| {
        let next = field.adjust(r, delta);
        enabled(
            control(
                el(),
                &format!("{id}-{suffix}"),
                &format!("{title} · {label}, {value}"),
                Intent::Rules(next),
            ),
            next.valid(),
        )
        .size(
            if p.large { 44. } else { 31. },
            if p.large { 44. } else { 32. },
        )
        .center()
        .radius(8.)
        .hover(p.hover)
        .press(p.tint)
        .child(glyph(shape, 15., p.accent))
    };
    row()
        .grow(1.)
        .min_h(57.)
        .px(12.)
        .py(8.)
        .radius(12.)
        .border(1., p.line)
        .fill(p.raised)
        .center_y()
        .gap(5.)
        .child(label_text(label, 13., p.ink).grow(1.).wrap())
        .child(
            row()
                .gap(2.)
                .radius(9.)
                .border(1., p.stroke)
                .center_y()
                .child(step("minus", "Diminuir", &icons::MINUS, -1))
                .child(el().w(67.).center().child(copy(&value, 13., p.ink)))
                .child(step("plus", "Aumentar", &icons::PLUS, 1)),
        )
}

pub(super) fn view(s: &Dashboard, p: Style) -> El {
    let rules = s.rules();
    let mut modes = col().gap(7.).role("radiogroup").label("Retorno simulado");
    for (index, mode) in ReturnMode::ALL.into_iter().enumerate() {
        let (shape, description) = match mode {
            ReturnMode::Specific => (
                &icons::KEY,
                "Use a tecla escolhida depois de confirmar a proximidade.",
            ),
            ReturnMode::Any => (
                &icons::SIGNAL,
                "Pressione uma nova tecla após a confirmação.",
            ),
            ReturnMode::Automatic => (
                &icons::PLAY,
                "A sessão simulada reabre quando o sinal se estabiliza.",
            ),
            ReturnMode::Password => (&icons::LOCK, "Sempre simule a autenticação por senha."),
        };
        let selected = rules.mode == mode;
        let color = if selected { p.accent } else { p.soft };
        let option = control(
            row(),
            &format!("mode-{index}"),
            mode.title(),
            Intent::Rules(Rules { mode, ..rules }),
        )
        .role("radio")
        .checked(selected)
        .h(57.)
        .gap(13.)
        .center_y()
        .px(16.)
        .radius(12.)
        .border(1., if selected { p.accent } else { p.line })
        .fill(if selected { p.hero } else { p.raised })
        .hover_border(p.accent)
        .child(glyph(shape, 19., color))
        .child(
            col()
                .grow(1.)
                .gap(2.)
                .child(label_text(mode.title(), 14., p.ink))
                .child(copy(description, 12.5, p.soft)),
        )
        .child(radio(p, selected));
        modes = modes.child(option);
    }
    let mut body = col()
        .gap(12.)
        .child(p.heading("Retorno simulado"))
        .child(modes);
    if rules.mode == ReturnMode::Specific && rules.shortcut.is_none() {
        body = body.child(
            p.help("Escolha uma tecla. Sem ela, o retorno exige senha.")
                .key("no-key"),
        );
    }
    if rules.mode == ReturnMode::Specific {
        let mut keys = row()
            .center_y()
            .gap(6.)
            .child(label_text("Tecla escolhida", 13., p.ink).grow(1.));
        for (index, key) in Shortcut::ALL.into_iter().enumerate() {
            let selected = Some(key) == rules.shortcut;
            keys = keys.child(
                p.button(
                    &format!("key-{index}"),
                    key.title(),
                    None,
                    if selected {
                        Kind::Selected
                    } else {
                        Kind::Secondary
                    },
                    Intent::Rules(Rules {
                        shortcut: Some(key),
                        ..rules
                    }),
                )
                .h(if p.large { 44. } else { 32. })
                .checked(selected),
            );
        }
        body = body.child(keys.key("shortcut-options"));
    }
    for (id, left, right) in [
        ("delays", Field::Delay, Field::Return),
        ("limits", Field::Absence, Field::Validity),
    ] {
        body = body.child(
            row()
                .key(id)
                .gap(12.)
                .child(stepper(p, rules, left))
                .child(stepper(p, rules, right)),
        );
    }
    let wake = p.toggle(
        "wake",
        "Exigir senha",
        rules.password_on_wake,
        Intent::Rules(Rules {
            password_on_wake: !rules.password_on_wake,
            ..rules
        }),
    );
    let tip = "A validade conta desde a última senha simulada. A ausência conta desde a saída. \
               O primeiro limite atingido exige senha. Bluetooth e tecla não comprovam identidade.";
    body.child(
        row()
            .key("suspension")
            .justify_between()
            .center_y()
            .child(label_text("Após a suspensão", 14., p.ink))
            .child(wake),
    )
    .child(p.help(tip).key("limits-help"))
    .child(footer(s, p, "Concluir", Intent::Finish).key("finish-setup"))
}
