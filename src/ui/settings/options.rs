use super::*;
use perto::{activity::Event, preferences::Retention};
use rune::{LoginItemStatus, col, row};

fn switch(p: Style, id: &str, label: &str, help: &str, value: bool, setting: Setting) -> El {
    control(
        row(),
        id,
        &format!("{label}. {help}"),
        Intent::Setting(setting),
    )
    .role("switch")
    .checked(value)
    .center_y()
    .gap(20.)
    .py(if p.large { 18. } else { 14. })
    .px(16.)
    .radius(12.)
    .hover(p.hover)
    .child(
        col()
            .grow(1.)
            .gap(4.)
            .child(label_text(label, 14., p.ink))
            .child(copy(help, 13., p.soft).w_full().wrap()),
    )
    .child(p.knob(value))
}

fn divider(p: Style) -> El {
    el().mx(16.).h(1.).fill(p.line)
}

pub(super) fn view(s: &Dashboard, p: Style) -> El {
    let opts = s.prefs.options;
    let desktop = &s.desktop;
    let enabled = s.storage == Storage::Ready;
    let can_apply = s.handle.is_some() && enabled;
    let login = matches!(
        desktop.login,
        Some(LoginItemStatus::Enabled | LoginItemStatus::RequiresApproval)
    );
    let startup = if desktop.login_error {
        "Não foi possível alterar a inicialização. Confira as opções do sistema."
    } else if desktop.busy {
        "Consultando o sistema…"
    } else {
        match desktop.login {
            Some(LoginItemStatus::RequiresApproval) => {
                "Aguardando aprovação nas opções de início do sistema."
            }
            Some(LoginItemStatus::NotFound) => {
                "Abra o aplicativo instalado para ativar esta opção."
            }
            Some(LoginItemStatus::Unsupported) => "O sistema não oferece esta opção.",
            _ => "Abrir o Perto em simulação após o login. A observação exige nova confirmação.",
        }
    };
    let notify = if desktop.notify_error {
        "Não foi possível exibir avisos. Verifique as permissões do sistema."
    } else if opts.notifications {
        match desktop.permission {
            Some(permission) if permission.is_allowed() => {
                "Avisar sobre previsões, bloqueios confirmados e falhas. Sem som."
            }
            Some(_) => "Avisos indisponíveis. Confira as permissões e reative a opção.",
            None => "Verificando se o sistema permite avisos…",
        }
    } else if cfg!(windows) {
        "Ativar avisos locais e registrar o Perto nas notificações do Windows."
    } else {
        "Receber avisos de previsão, bloqueio confirmado e falha de leitura."
    };
    let tray = match desktop.visible {
        Some(true) => "Use o ícone do Perto para abrir, pausar ou encerrar a observação.",
        Some(false) => "O sistema não exibe a bandeja. Minimize para continuar monitorando.",
        None => "Minimizar mantém o monitoramento. Fechar o Perto encerra a detecção.",
    };
    let general = p
        .card()
        .child(
            switch(
                p,
                "login-item",
                "Iniciar com o sistema",
                startup,
                login,
                Setting::Login,
            )
            .disabled(
                !can_apply
                    || desktop.busy
                    || !desktop.login.is_some_and(|status| {
                        status.is_supported() && status != LoginItemStatus::NotFound
                    }),
            ),
        )
        .child(divider(p))
        .child(
            switch(
                p,
                "notifications",
                "Notificações",
                notify,
                opts.notifications,
                Setting::Notifications,
            )
            .disabled(!can_apply),
        )
        .child(divider(p))
        .child(
            row()
                .gap(10.)
                .px(16.)
                .py(13.)
                .center_y()
                .child(glyph(&icons::INFO, 16., p.accent))
                .child(copy(tray, 13., p.soft).grow(1.).wrap()),
        );
    let privacy = row()
        .center_y()
        .justify_between()
        .child(p.heading("Privacidade"))
        .child(p.button(
            "view-history",
            "Ver atividade",
            Some(&icons::TIME),
            Kind::Link,
            Intent::Section(Section::Activity),
        ));
    let mut history = p.card().child(
        switch(
            p,
            "history-enable",
            "Registrar atividade",
            "Manter horários e motivos neste computador. Desativar apaga os registros.",
            opts.history,
            Setting::History,
        )
        .disabled(!enabled),
    );
    if opts.history {
        let mut periods = row().gap(6.);
        for (id, label, value) in [
            ("retention-day", "1 dia", Retention::Day),
            ("retention-week", "7 dias", Retention::Week),
            ("retention-month", "30 dias", Retention::Month),
        ] {
            let selected = opts.retention == value;
            periods = periods.child(
                p.button(
                    id,
                    label,
                    None,
                    if selected {
                        Kind::Selected
                    } else {
                        Kind::Secondary
                    },
                    Intent::Setting(Setting::Retention(value)),
                )
                .role("radio")
                .checked(selected)
                .disabled(!enabled),
            );
        }
        history = history.child(divider(p).key("retention-line")).child(
            row()
                .key("retention")
                .center_y()
                .py(13.)
                .px(16.)
                .gap(14.)
                .child(
                    col()
                        .gap(4.)
                        .grow(1.)
                        .child(label_text("Guardar por", 14., p.ink))
                        .child(copy("Até 256 registros", 13., p.soft)),
                )
                .child(periods),
        );
    }
    if s.history.failed() {
        history = history.child(p.help("Falha no histórico local. Abra a atividade para limpar o arquivo e tentar novamente.").key("history-error").role("status"));
    }
    let access = p
        .card()
        .child(
            switch(
                p,
                "contrast",
                "Alto contraste",
                "Reforçar textos, contornos e foco do teclado.",
                opts.high_contrast,
                Setting::Contrast,
            )
            .disabled(!enabled),
        )
        .child(divider(p))
        .child(
            switch(
                p,
                "large",
                "Controles maiores",
                "Ampliar botões, abas e ajustes de valores.",
                opts.large_controls,
                Setting::Large,
            )
            .disabled(!enabled),
        )
        .child(divider(p))
        .child(
            switch(
                p,
                "motion",
                "Reduzir movimento",
                "Evitar animações ao navegar e mudar opções.",
                opts.reduce_motion,
                Setting::Motion,
            )
            .disabled(!enabled),
        );
    col()
        .gap(12.)
        .child(p.heading("Geral"))
        .child(general)
        .child(privacy)
        .child(history)
        .child(p.heading("Acessibilidade").mt(8.))
        .child(access)
        .child(
            copy(
                "Perto 0.2 · Sem telemetria. A autenticação fica com o sistema.",
                12.5,
                p.soft,
            )
            .w_full()
            .wrap(),
        )
}

pub(super) fn activity(s: &Dashboard, p: Style) -> El {
    let rows = s.history.entries();
    let mut body = col().gap(14.).child(
        row()
            .center_y()
            .justify_between()
            .child(p.heading("Atividade local"))
            .child(p.button(
                "history-back",
                "Privacidade",
                Some(&icons::SETTINGS),
                Kind::Link,
                Intent::Section(Section::Options),
            )),
    );
    if s.history.failed() {
        body = body.child(
            p.help("Falha na leitura ou gravação local. Limpe o histórico para reiniciar.")
                .role("status"),
        );
    }
    if rows.is_empty() && !s.history.failed() {
        return body.child(p.help(if s.prefs.options.history {
            "Nenhuma atividade registrada. As simulações ficam apenas em Teste."
        } else {
            "Registro desativado. Para acompanhar a atividade local, ative Registrar atividade nas opções de privacidade."
        }));
    }
    let controls = if s.confirm_clear {
        row()
            .gap(9.)
            .child(p.button(
                "keep-history",
                "Cancelar",
                None,
                Kind::Secondary,
                Intent::ConfirmClear(false),
            ))
            .child(p.button(
                "delete-history",
                "Apagar tudo",
                None,
                Kind::Primary,
                Intent::ClearHistory,
            ))
    } else {
        row().child(p.button(
            "clear-history",
            "Limpar",
            None,
            Kind::Secondary,
            Intent::ConfirmClear(true),
        ))
    };
    body = body.child(
        row()
            .center_y()
            .gap(12.)
            .child(
                copy(
                    if s.confirm_clear {
                        "Apagar o histórico deste computador?"
                    } else {
                        "Horário local · Monitor Bluetooth"
                    },
                    13.,
                    p.soft,
                )
                .grow(1.)
                .wrap(),
            )
            .child(controls),
    );
    const PER_PAGE: usize = 12;
    let pages = rows.len().div_ceil(PER_PAGE).max(1);
    let index = s.history_page.min(pages - 1);
    let mut list = col().key(format!("activity-{index}"));
    for (i, entry) in rows
        .iter()
        .skip(index * PER_PAGE)
        .take(PER_PAGE)
        .enumerate()
    {
        let (icon, tone) = match entry.event {
            Event::Confirmed | Event::ExternalLock | Event::Requested => {
                (&icons::LOCK, Tone::Accent)
            }
            Event::Opened | Event::Calibrated | Event::Armed => (&icons::TICK, Tone::Green),
            Event::SessionFault | Event::RadioFault | Event::IdentityFault | Event::LockFault => {
                (&icons::INFO, Tone::Amber)
            }
            _ => (&icons::TIME, Tone::Accent),
        };
        list = list.child(
            row()
                .key(format!("entry-{i}"))
                .gap(12.)
                .py(10.)
                .center_y()
                .border_sides([0., 0., 1., 0.], p.line)
                .child(p.tile(icon, tone, 30.).radius(15.))
                .child(label_text(entry.event.title(), 13.5, p.ink).grow(1.).wrap())
                .child(copy(&entry.local_time(), 12.5, p.soft)),
        );
    }
    body = body.child(list);
    if pages > 1 {
        body = body.child(
            row()
                .center_y()
                .justify_between()
                .child(
                    p.button(
                        "history-prev",
                        "Anterior",
                        None,
                        Kind::Secondary,
                        Intent::HistoryPage(index.saturating_sub(1)),
                    )
                    .disabled(index == 0),
                )
                .child(copy(&format!("{} de {pages}", index + 1), 13., p.soft))
                .child(
                    p.button(
                        "history-next",
                        "Próxima",
                        None,
                        Kind::Secondary,
                        Intent::HistoryPage(index + 1),
                    )
                    .disabled(index + 1 >= pages),
                ),
        );
    }
    body
}
