//! Typed error catalog. Every message starts with its code and a colon.

use std::fmt;

pub const ERR_INVALID_REQUEST: &str = "ERR_INVALID_REQUEST";
pub const ERR_INVALID_INPUT: &str = "ERR_INVALID_INPUT";
pub const ERR_INVALID_CONFIG: &str = "ERR_INVALID_CONFIG";
pub const ERR_DECODE_FAILED: &str = "ERR_DECODE_FAILED";
pub const ERR_MODEL_EXISTS: &str = "ERR_MODEL_EXISTS";
pub const ERR_MODEL_INVALID: &str = "ERR_MODEL_INVALID";
pub const ERR_RUNTIME_MISSING: &str = "ERR_RUNTIME_MISSING";
pub const ERR_INFERENCE_FAILED: &str = "ERR_INFERENCE_FAILED";
pub const ERR_NETWORK: &str = "ERR_NETWORK";
pub const ERR_UPDATE_FAILED: &str = "ERR_UPDATE_FAILED";
pub const ERR_SHUTTING_DOWN: &str = "ERR_SHUTTING_DOWN";

/// An error with a stable code from the catalog above.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
}

impl Error {
    pub fn new(code: &'static str, detail: impl fmt::Display) -> Self {
        Error {
            code,
            message: format!("{code}: {detail}"),
        }
    }

    /// The `{"code","message"}` object used in JSON responses.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "code": self.code, "message": self.message })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
