use std::fmt;
use std::io;
use std::path::PathBuf;

/// Errors surfaced by runtime services, with the path that caused them when relevant.
#[derive(Debug)]
pub enum ServiceError {
    Core(vl_core::CoreError),
    Io { path: PathBuf, source: io::Error },
    Invalid(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Core(error) => write!(f, "{error}"),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Core(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            Self::Invalid(_) => None,
        }
    }
}

impl From<vl_core::CoreError> for ServiceError {
    fn from(error: vl_core::CoreError) -> Self {
        Self::Core(error)
    }
}
