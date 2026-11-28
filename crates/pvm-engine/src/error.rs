use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Failures reported by the engine.
///
/// The variants carry enough structure for an interface to react (a locked
/// session, a wrong password, a conflict) instead of parsing a string. Messages
/// are lowercase sentence fragments, matching the core crate; interfaces that
/// present them as sentences call [`Error::sentence`].
#[derive(Debug)]
pub enum Error {
    /// Anything raised by the core crate.
    Core(pvm_core::error::Error),
    /// The operation needs an unlocked vault.
    Locked,
    /// The master password was rejected.
    Auth(String),
    /// Another process replaced the vault file while it was unlocked.
    Changed,
    /// An account or entry name does not exist.
    NotFound(String),
    /// A name is already taken.
    Conflict(String),
    /// The caller passed something invalid.
    Usage(String),
    /// A filesystem failure.
    Io(std::io::Error),
    /// A serialization failure outside the vault payload.
    Json(serde_json::Error),
    /// The user declined a confirmation; nothing was written.
    Cancelled,
    /// Everything else.
    Other(String),
}

impl Error {
    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    pub fn auth(message: impl Into<String>) -> Self {
        Self::Auth(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound(message.into())
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict(message.into())
    }

    /// A stable, machine-readable category for bindings.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Core(pvm_core::error::Error::Usage(_)) | Self::Usage(_) => "usage",
            Self::Core(pvm_core::error::Error::Auth(_)) | Self::Auth(_) => "auth",
            Self::Core(_) => "core",
            Self::Locked => "locked",
            Self::Changed => "changed",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::Cancelled => "cancelled",
            Self::Io(_) => "io",
            Self::Json(_) => "json",
            Self::Other(_) => "other",
        }
    }

    /// Process exit code for the CLI: 2 for a usage error, 1 otherwise.
    pub fn code(&self) -> i32 {
        if self.kind() == "usage" { 2 } else { 1 }
    }

    /// The same message formatted as a sentence, for graphical interfaces.
    pub fn sentence(&self) -> String {
        let text = self.to_string();
        let mut chars = text.chars();
        match chars.next() {
            Some(first) if first.is_ascii_lowercase() => {
                format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
            }
            _ => text,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Core(error) => write!(f, "{error}"),
            Self::Locked => write!(f, "the vault is locked"),
            Self::Changed => write!(
                f,
                "the vault file changed on disk; lock and unlock to reload it"
            ),
            Self::Auth(message)
            | Self::NotFound(message)
            | Self::Conflict(message)
            | Self::Usage(message)
            | Self::Other(message) => write!(f, "{message}"),
            Self::Cancelled => write!(f, "operation cancelled"),
            Self::Io(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "invalid data: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Core(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            _ => None,
        }
    }
}

impl From<pvm_core::error::Error> for Error {
    fn from(error: pvm_core::error::Error) -> Self {
        match error {
            pvm_core::error::Error::Auth(message) => Self::Auth(message),
            pvm_core::error::Error::Usage(message) => Self::Usage(message),
            other => Self::Core(other),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}
