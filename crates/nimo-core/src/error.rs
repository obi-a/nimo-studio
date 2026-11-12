use serde::Serialize;
use serde_json::{Value, json};
use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Serialize)]
pub struct Error {
    pub code: String,
    pub message: String,
    pub context: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggested_command: Option<String>,
    #[serde(skip)]
    pub exit: i32,
}

impl Error {
    pub fn new(exit: i32, code: &str, message: impl Into<String>) -> Self {
        Self {
            exit,
            code: code.into(),
            message: redact(&message.into()),
            context: json!({}),
            suggested_command: None,
        }
    }
    pub fn context(mut self, context: Value) -> Self {
        self.context = context;
        self
    }
    pub fn suggest(mut self, command: &str) -> Self {
        self.suggested_command = Some(command.into());
        self
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::new(10, "IO_ERROR", e.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::new(2, "INVALID_JSON", e.to_string())
    }
}

/// Redact environment credentials and URL queries before diagnostics cross a boundary.
pub fn redact(message: &str) -> String {
    let mut text = message.to_owned();
    for (key, value) in std::env::vars() {
        if value.len() >= 4
            && ["KEY", "TOKEN", "SECRET", "PASSWORD"]
                .iter()
                .any(|p| key.contains(p))
        {
            text = text.replace(&value, "[REDACTED]");
        }
    }
    text.split_whitespace()
        .map(|word| {
            if (word.contains("https://") || word.contains("http://")) && word.contains('?') {
                format!("{}?[REDACTED]", word.split('?').next().unwrap_or("[URL]"))
            } else {
                word.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
