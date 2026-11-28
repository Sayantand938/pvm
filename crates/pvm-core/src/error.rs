use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Every failure the CLI can report.
#[derive(Debug)]
pub enum Error {
    /// An operating-system error.
    Io(std::io::Error),
    /// A serialization error (should only happen on a corrupt payload).
    Json(serde_json::Error),
    /// The vault could not be opened: wrong password or damaged payload.
    Auth(String),
    /// The user invoked the command incorrectly; exit code 2.
    Usage(String),
    /// Everything else; exit code 1.
    Run(String),
}

impl Error {
    pub fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    pub fn run(message: impl Into<String>) -> Self {
        Self::Run(message.into())
    }

    /// The vault could not be decrypted with the supplied password.
    pub fn auth(message: impl Into<String>) -> Self {
        Self::Auth(message.into())
    }

    pub fn code(&self) -> i32 {
        match self {
            Self::Usage(_) => 2,
            _ => 1,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::Json(err) => write!(f, "invalid vault payload: {err}"),
            Self::Auth(message) | Self::Usage(message) | Self::Run(message) => {
                write!(f, "{message}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Json(err) => Some(err),
            Self::Auth(_) | Self::Usage(_) | Self::Run(_) => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<serde_json::Error> for Error {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}
