use super::*;

impl Policy {
    fn begin_departure(&mut self, since: Duration, lost: bool) {
        self.departed_at = Some(since);
        self.lost = lost;
        self.note(
            Phase::Leaving,
            if lost {
                "Sem sinal. Aguardando o tempo de saída."
            } else {
                "Sinal fraco. Aguardando o tempo de saída."
            },
        );
    }

    pub(super) fn missing(&mut self, since: Duration) {
        self.near_since = None;
        match self.phase {
            Phase::Returning | Phase::AwaitKey => {
                self.note(
                    Phase::Locked,
                    "Leitura vencida. Confirme a proximidade de novo.",
                );
            }
            Phase::Open if self.present => self.begin_departure(since, true),
            Phase::Leaving if !self.lost => {
                // A switch from weak signal to silence is still the same departure.
                self.lost = true;
                self.note(
                    Phase::Leaving,
                    "Sinal perdido durante a saída. Retorno só com senha.",
                );
            }
            Phase::Pending => self.lost = true,
            _ => {}
        }
    }

    pub(super) fn measure(&mut self, sample: Reading) {
        let Some(dbm) = self.rssi() else { return };
        // A raw reading outside the qualifying band also breaks continuous evidence.
        let near = dbm >= self.rules.near_dbm && sample.dbm >= self.rules.near_dbm;
        let far = dbm <= self.rules.far_dbm && sample.dbm <= self.rules.far_dbm;

        if self.phase.can_return() {
            self.return_sample(near, sample.at);
            return;
        }
        if !matches!(self.phase, Phase::Open | Phase::Leaving) {
            return;
        }
        if near {
            let since = *self.near_since.get_or_insert(sample.at);
            if !self.present && sample.at.saturating_sub(since) >= self.rules.return_delay() {
                self.present = true;
                self.note(Phase::Open, "Presença inicial confirmada.");
            }
        } else {
            self.near_since = None;
        }
        if !self.present {
            return;
        }
        if far {
            if self.phase == Phase::Open {
                self.begin_departure(sample.at, false);
            }
        } else if self.phase == Phase::Leaving {
            self.lost = false;
            self.departed_at = None;
            self.note(Phase::Open, "Saída interrompida. A sessão continua aberta.");
        }
    }

    fn return_sample(&mut self, near: bool, at: Duration) {
        if !near {
            self.near_since = None;
            if self.phase != Phase::Locked {
                self.note(
                    Phase::Locked,
                    "Proximidade interrompida. Retorno cancelado.",
                );
            }
        } else if self.phase == Phase::Locked {
            self.near_since = Some(at);
            self.note(Phase::Returning, "Sinal próximo. Confirmando o retorno.");
        } else if self.phase == Phase::Returning
            && self
                .near_since
                .is_some_and(|start| at.saturating_sub(start) >= self.rules.return_delay())
        {
            match self.rules.mode {
                ReturnMode::Automatic => self.reopen("Retorno automático simulado."),
                ReturnMode::Specific | ReturnMode::Any => {
                    self.note(
                        Phase::AwaitKey,
                        "Proximidade confirmada. Pressione uma nova tecla.",
                    );
                }
                ReturnMode::Password => self.require_password("A regra de retorno exige senha."),
            }
        }
    }

    pub(super) fn request_if_due(&mut self) -> Effect {
        // The configured tolerance can be shorter than the median's maximum age.
        if self.phase == Phase::Open
            && self.present
            && let Some(last) = self.filter.last()
            && self.now.saturating_sub(last.at) >= self.rules.exit_delay()
        {
            self.filter.reset(self.now);
            self.missing(last.at);
        }
        if self.paused
            || self.fault.is_some()
            || self.phase != Phase::Leaving
            || self.remaining() != Some(Duration::ZERO)
        {
            return Effect::None;
        }
        self.present = false;
        self.requested_at = Some(self.now);
        if self.lost {
            self.password_at = None;
            self.note(
                Phase::Pending,
                "Sinal perdido. Bloqueio solicitado, retorno só com senha.",
            );
        } else {
            self.note(
                Phase::Pending,
                "Tempo de saída atingido. Aguardando confirmação.",
            );
        }
        Effect::RequestLock
    }
}
