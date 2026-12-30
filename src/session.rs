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

pub trait Session {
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
    Lock(LockError),
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Permission => "Acesso ao Bluetooth negado. Confira as permissões do Windows.",
            Self::Radio => "Rádio Bluetooth LE desligado ou incompatível.",
            Self::Read => "A leitura Bluetooth foi interrompida. Inicie uma nova observação.",
            Self::Session => "Sessão indisponível. Verifique o acesso local ao Windows.",
            Self::Identity => "Referência alterada ou instável. Selecione o aparelho novamente.",
            Self::Lock(error) => error.message(),
        }
    }
}
