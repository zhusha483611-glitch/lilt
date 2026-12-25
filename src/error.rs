use std::fmt::{Display, Formatter};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppError {
    Cancelled,
    InvalidInput(String),
    Network(String),
    Parse(String),
    Playback(String),
    Platform(String),
    Storage(String),
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("Operation cancelled"),
            Self::InvalidInput(message)
            | Self::Network(message)
            | Self::Parse(message)
            | Self::Playback(message)
            | Self::Platform(message)
            | Self::Storage(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AppError {}

pub type AppResult<T> = Result<T, AppError>;
