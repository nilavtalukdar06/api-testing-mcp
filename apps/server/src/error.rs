#[derive(Debug)]
pub enum Error {
    Tool(String),
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Tool(message) | Error::Internal(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Error::Internal(format!("database error: {error}"))
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Internal(error.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Error::Internal(format!("unexpected stored data: {error}"))
    }
}

#[macro_export]
macro_rules! tool_error {
    ($($part:tt)*) => { $crate::error::Error::Tool(format!($($part)*)) };
}

#[macro_export]
macro_rules! bail {
    ($($part:tt)*) => { return Err($crate::tool_error!($($part)*)) };
}
