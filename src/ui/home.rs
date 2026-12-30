use super::{icons, state::*, style::*};
use perto::{
    monitor::Mode,
    policy::{Phase, Record},
    preferences::Example,
    rules::ReturnMode,
};
use rune::{El, col, row};

pub(super) fn view(s: &Dashboard, p: Style) -> El {
    let action = if s.live.is_none() && s.sim.policy().fault().is_some() {
        p.button(
            "home-test",
            "Ver falha no teste",
            Some(&icons::OFF),
            Kind::Secondary,
            Intent::Page(Page::Test),
        )
    } else if s
        .live
        .as_ref()
        .is_some_and(|l| l.selected.is_none() || matches!(l.mode, Mode::Unavailable(_)))
    {
        p.button(
            "home-devices",
            "Ver aparelhos",
            Some(&icons::BLUETOOTH),
            Kind::Secondary,
            Intent::Section(Section::Device),
        )
    } else {
        p.toggle(
            "pause",
            if s.paused() {
                "Monitoramento pausado"
            } else {
                "Monitoramento ativo"
            },
            !s.paused(),
            Intent::Pause,
        )
    };
    let mut page = col()
        .gap(18.)
        .w_full()
        .child(p.title("Início", action))
        .child(hero(s, p))
        .child(summary(s, p));
    let mut activity = col().gap(6.).child(p.heading("Atividade recente"));
    if let Some(live) = &s.live {
        let message = match live.countdown {
            Some(seconds) => format!("{} Restam {seconds} s.", live.message),
            None => live.message.to_owned(),
        };
        activity = activity.child(p.help(&message).key("current-decision").role("status"));
        if let Some(preview) = live.preview.filter(|&msg| msg != live.message) {
            activity = activity.child(
                copy(preview, 13., p.soft)
                    .key("last-preview")
                    .w_full()
                    .wrap(),
            );
        }
    } else {
        for record in s.sim.policy().history().iter().take(3) {
            activity = activity.child(event(*record, p));
        }
    }
    page = page.child(activity);
    page.child(
        copy(
            "Minimizar mantém o monitoramento. Fechar o Perto encerra a detecção.",
            12.,
            p.soft,
        )
        .w_full()
        .wrap(),
    )
}

pub(super) fn event(record: Record, p: Style) -> El {
    let (shape, tone) = match record.phase {
        Phase::Open => (&icons::TICK, Tone::Green),
        Phase::Leaving | Phase::Returning => (&icons::TIME, Tone::Amber),
        Phase::AwaitKey => (&icons::KEY, Tone::Accent),
        _ => (&icons::LOCK, Tone::Accent),
    };
    let detail = if p.compact {
        col()
            .grow(1.)
            .gap(3.)
            .child(label_text(record.phase.title(), 13., p.ink))
            .child(copy(record.reason, 12.5, p.soft).w_full().wrap())
    } else {
        row()
            .grow(1.)
            .gap(10.)
            .center_y()
            .child(copy(record.phase.title(), 13.5, p.ink).w(203.))
            .child(copy(record.reason, 12.5, p.soft).grow(1.).wrap())
    };
    row()
        .w_full()
        .center_y()
        .gap(12.)
        .py(10.)
        .border_sides([0., 0., 1., 0.], p.line)
        .child(p.tile(shape, tone, 30.).radius(15.))
        .child(detail)
        .child(copy(&elapsed(record.at), 12., p.soft))
}

fn summary(s: &Dashboard, p: Style) -> El {
    let rules = s.rules();
    let (title, back) = if s.live.is_some() {
        ("Ao voltar", "Autenticação do Windows".to_string())
    } else {
        let text = match rules.mode {
            ReturnMode::Specific => rules.shortcut.map_or("Somente senha".into(), |k| {
                format!("Pressionar {}", k.title())
            }),
            ReturnMode::Any => "Pressionar qualquer tecla".into(),
            ReturnMode::Automatic => format!("Automático após {} s", rules.return_seconds),
            ReturnMode::Password => "Somente senha".into(),
        };
        ("Retorno simulado", text)
    };
    let rule = |id, shape, tone, caption: &str, value: &str| {
        control(
            row(),
            id,
            &format!("{caption}, {value}"),
            Intent::Section(Section::Rules),
        )
        .center_y()
        .grow(1.)
        .h(80.)
        .px(15.)
        .gap(12.)
        .radius(14.)
        .fill(p.raised)
        .border(1., p.line)
        .hover(p.hover)
        .child(p.tile(shape, tone, 39.))
        .child(
            col()
                .grow(1.)
                .gap(4.)
                .child(copy(caption, 12.5, p.soft))
                .child(label_text(value, 14., p.ink).w_full().wrap()),
        )
    };
    let exit = if s.live.is_none() && s.sim.policy().fault().is_some() {
        "Indisponível".into()
    } else if s.paused() {
        "Bloqueio pausado".into()
    } else if matches!(s.live.as_ref().map(|l| l.mode), Some(Mode::Reading)) {
        format!("Prever saída em {} s", rules.exit_seconds)
    } else if matches!(s.live.as_ref().map(|l| l.mode), Some(Mode::Unavailable(_))) {
        "Indisponível".into()
    } else {
        format!("Bloquear após {} s", rules.exit_seconds)
    };
    col()
        .gap(8.)
        .child(
            row()
                .justify_between()
                .center_y()
                .child(p.heading("Regras de acesso"))
                .child(p.button(
                    "edit-rules",
                    "Editar regras",
                    Some(&icons::NEXT),
                    Kind::Link,
                    Intent::Section(Section::Rules),
                )),
        )
        .child(
            row()
                .gap(12.)
                .child(rule(
                    "exit-rule",
                    &icons::LOCK,
                    Tone::Accent,
                    "Ao se afastar",
                    &exit,
                ))
                .child(rule("return-rule", &icons::KEY, Tone::Green, title, &back)),
        )
}

fn hero(s: &Dashboard, p: Style) -> El {
    let (name, level, art) = if let Some(live) = &s.live {
        (
            live.selected
                .as_ref()
                .map_or("Escolha um aparelho", |d| d.name.as_str()),
            live.rssi,
            &icons::BLUETOOTH,
        )
    } else {
        (
            s.prefs.example.name(),
            s.sim.displayed_rssi(),
            match s.prefs.example {
                Example::Watch => &icons::WATCH,
                Example::Phone => &icons::PHONE,
            },
        )
    };
    let (label, tone) = match level {
        _ if s.live.is_none() && s.sim.policy().fault().is_some() => ("Indisponível", Tone::Amber),
        _ if s.paused() => ("Pausado", Tone::Amber),
        Some(v) if v >= s.rules().near_dbm => ("Por perto", Tone::Green),
        Some(v) if v <= s.rules().far_dbm => ("Afastado", Tone::Amber),
        Some(_) => ("Em transição", Tone::Amber),
        None => ("Sem leitura", Tone::Amber),
    };
    let mut meta = row()
        .gap(8.)
        .center_y()
        .child(glyph(&icons::SIGNAL, 16., p.accent))
        .child(label_text(
            &level.map_or("Sem sinal".into(), dbm),
            13.,
            p.ink,
        ))
        .child(copy("·", 14., p.soft))
        .child(copy(s.mode(), 13., p.soft));
    if s.paused() {
        meta = copy("Detecção pausada", 13., p.soft);
    }
    let h = if p.compact { 208. } else { 228. };
    let art_size = if s.live.is_some() {
        110.
    } else if p.compact {
        180.
    } else {
        215.
    };
    let cx = p.width - if p.compact { 123. } else { 168. };
    let pad = if p.compact { 22. } else { 30. };
    let tools = row()
        .gap(10.)
        .child(p.button(
            "try",
            "Testar regras",
            Some(&icons::PLAY),
            Kind::Primary,
            Intent::Page(Page::Test),
        ))
        .child(p.button(
            "calibrate",
            "Calibrar",
            Some(&icons::SETTINGS),
            Kind::Secondary,
            Intent::Section(Section::Calibration),
        ));
    row()
        .h(h)
        .w_full()
        .center_y()
        .px(pad)
        .radius(16.)
        .clip_rounded(16.)
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [(0., p.hero), (0.43, p.hero), (1., p.glow)],
        )
        .child(
            glyph(&icons::WAVES, 520., p.wave)
                .key("proximity-waves")
                .absolute(cx - 260., h / 2. - 260.),
        )
        .child(glyph(art, art_size, p.accent).absolute(cx - art_size / 2., (h - art_size) / 2.))
        .child(
            col()
                .w(cx - art_size / 2. - pad - 10.)
                .gap(6.)
                .child(p.badge(label, tone).mb(5.))
                .child(
                    label_text(name, if p.compact { 27. } else { 32. }, p.ink)
                        .truncate()
                        .label(name.to_string()),
                )
                .child(meta)
                .child(tools.mt(15.)),
        )
}
