//! The only capability a real session adapter can be given is a lock request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    Cancelled,
    Denied,
    Failed,
    Timeout,
}

impl LockError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Cancelled => "Bloqueio cancelado por alteração no monitor. Observe novamente.",
            Self::Denied => "O sistema recusou o bloqueio.",
            Self::Failed => "Falha ao solicitar o bloqueio.",
            Self::Timeout => "O sistema não confirmou o bloqueio.",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Notice {
    Locked,
    Unlocked,
    Failed(Failure),
}

/// BLE can remain useful in read-only mode when session control is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limitation {
    Desktop,
    Logind,
    Locker,
    MacSession,
}

impl Limitation {
    pub fn message(self) -> &'static str {
        match self {
            Self::Desktop => {
                "Somente leitura. Use uma sessão local do GNOME ou KDE em Wayland ou X11."
            }
            Self::Logind => {
                "O logind não confirmou uma sessão gráfica local ativa. Bloqueio indisponível."
            }
            Self::Locker => {
                "Não foi possível verificar o bloqueador da área de trabalho. Somente leitura."
            }
            Self::MacSession => {
                "O macOS permite medir o sinal. Esta versão não pode confirmar um bloqueio seguro nessa sessão."
            }
        }
    }
}

pub trait Session {
    fn limitation(&self) -> Option<Limitation> {
        None
    }

    fn notices(&mut self, _pending: bool) -> Vec<Notice> {
        Vec::new()
    }

    /// Success means the request was submitted. Confirmation is a separate notification.
    fn request_lock(&mut self) -> Result<(), LockError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boundary {
    Boot,
    Logout,
    Hibernate,
    ManualLock,
    Inactivity,
    Restart,
    Unknown,
}

impl Boundary {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Boot => "Primeiro acesso após iniciar. Use a senha.",
            Self::Logout => "Fim da sessão. Entre novamente com senha.",
            Self::Hibernate => "Hibernação. Entre novamente com senha.",
            Self::ManualLock => "Bloqueio manual. Use a senha.",
            Self::Inactivity => "Bloqueio externo por inatividade. Use a senha.",
            Self::Restart => "Monitor reiniciado. Use a senha.",
            Self::Unknown => "Tempo ou autenticação incertos. Use a senha.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Permission,
    Radio,
    Read,
    Session,
    Identity,
    NoReference,
    Bundle,
    Lock(LockError),
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Permission => "Acesso ao Bluetooth negado. Confira as permissões do sistema.",
            Self::Radio => "Rádio Bluetooth LE desligado ou incompatível.",
            Self::Read => "A leitura Bluetooth foi interrompida. Inicie uma nova observação.",
            Self::Session => "Sessão indisponível. Verifique a sessão local e tente novamente.",
            Self::Bundle => "Abra o Perto.app para autorizar o acesso ao Bluetooth no macOS.",
            Self::NoReference => {
                "Nenhum aparelho pareado com endereço público estável. Use a simulação."
            }
            Self::Identity => "Referência alterada ou instável. Selecione o aparelho novamente.",
            Self::Lock(error) => error.message(),
        }
    }
}
