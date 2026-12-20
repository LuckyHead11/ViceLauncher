use std::fmt;

/// Errors raised by the platform-neutral core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    Json { context: String, message: String },
    Invalid(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json { context, message } => write!(f, "{context}: {message}"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for CoreError {}
