//! Flags, environment variables, and the paths derived from them.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::errors::{Error, Result, ERR_INVALID_CONFIG, ERR_INVALID_REQUEST};
use crate::model::SessionConfig;
use crate::PRETTY;

const DEFAULT_MAX_BYTES: u64 = 26_214_400;

/// How the category scores of several models become one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Combine {
    Mean,
    Max,
    None,
}

impl Combine {
    pub fn parse(s: &str) -> Result<Combine> {
        match s {
            "mean" => Ok(Combine::Mean),
            "max" => Ok(Combine::Max),
            "none" => Ok(Combine::None),
            _ => Err(Error::new(
                ERR_INVALID_REQUEST,
                format!("unknown combine {s:?} (mean, max, none)"),
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Combine::Mean => "mean",
            Combine::Max => "max",
            Combine::None => "none",
        }
    }
}

pub struct Opts {
    /// First positional argument; empty when there is none.
    pub command: String,
    /// -h was given after a command.
    pub help: bool,
    pub models_dir: PathBuf,
    pub models: Vec<String>,
    pub combine: Combine,
    pub ort_lib: Option<PathBuf>,
    pub max_bytes: u64,
    pub concurrency: usize,
    pub sessions: SessionConfig,
    pub shutdown_timeout_ms: u64,
    pub files: Vec<String>,
    pub check: bool,
    pub force: bool,
    pub recursive: bool,
}

/// Parses the command, its flags (before or after it), and the positional files.
pub fn parse_opts(mut parser: lexopt::Parser) -> Result<Opts> {
    use lexopt::prelude::*;
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    let env_num = |k: &str, default: u64| -> Result<u64> {
        match env(k) {
            Some(v) => v
                .to_string_lossy()
                .parse()
                .map_err(|e| Error::new(ERR_INVALID_CONFIG, format!("{k}: {e}"))),
            None => Ok(default),
        }
    };
    let bad = |e: lexopt::Error| Error::new(ERR_INVALID_REQUEST, e);
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get()) as u64;
    if let Some(v) = env("CENSORIA_PRETTY") {
        let pretty = v.to_string_lossy().parse::<bool>();
        PRETTY.store(
            pretty.map_err(|e| Error::new(ERR_INVALID_CONFIG, format!("CENSORIA_PRETTY: {e}")))?,
            Ordering::Relaxed,
        );
    }
    let mut o = Opts {
        command: String::new(),
        help: false,
        models_dir: env("CENSORIA_MODELS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(default_models_dir),
        models: Vec::new(),
        combine: match env("CENSORIA_COMBINE") {
            Some(v) => Combine::parse(&v.to_string_lossy())?,
            None => Combine::Mean,
        },
        ort_lib: env("ORT_DYLIB_PATH").map(PathBuf::from),
        max_bytes: env_num("CENSORIA_MAX_BYTES", DEFAULT_MAX_BYTES)?,
        concurrency: env_num("CENSORIA_CONCURRENCY", cpus)? as usize,
        sessions: SessionConfig {
            sessions: env_num("CENSORIA_SESSIONS", 1)? as usize,
            intra_threads: env_num("CENSORIA_INTRA_THREADS", 0)? as usize,
        },
        shutdown_timeout_ms: env_num("CENSORIA_SHUTDOWN_TIMEOUT_MS", 10000)?,
        files: Vec::new(),
        check: false,
        force: false,
        recursive: false,
    };
    let mut models_flag = Vec::new();
    while let Some(arg) = parser.next().map_err(bad)? {
        match arg {
            Long("models-dir") => o.models_dir = parser.value().map_err(bad)?.into(),
            Long("model") => models_flag.push(parser.value().map_err(bad)?.string().map_err(bad)?),
            Long("combine") => {
                o.combine = Combine::parse(&parser.value().map_err(bad)?.string().map_err(bad)?)?
            }
            Long("pretty") => PRETTY.store(true, Ordering::Relaxed),
            Long("check") => o.check = true,
            Long("force") => o.force = true,
            Long("recursive") => o.recursive = true,
            Long("ort-lib") => o.ort_lib = Some(parser.value().map_err(bad)?.into()),
            Long("max-bytes") => o.max_bytes = parser.value().map_err(bad)?.parse().map_err(bad)?,
            Long("concurrency") => {
                o.concurrency = parser.value().map_err(bad)?.parse().map_err(bad)?
            }
            Long("sessions") => {
                o.sessions.sessions = parser.value().map_err(bad)?.parse().map_err(bad)?
            }
            Long("intra-threads") => {
                o.sessions.intra_threads = parser.value().map_err(bad)?.parse().map_err(bad)?
            }
            Long("shutdown-timeout-ms") => {
                o.shutdown_timeout_ms = parser.value().map_err(bad)?.parse().map_err(bad)?
            }
            Short('h') | Long("help") => o.help = true,
            Short('v') | Long("version") if o.command.is_empty() => o.command = "version".into(),
            Value(v) if o.command.is_empty() => o.command = v.string().map_err(bad)?,
            Value(v) => o.files.push(v.string().map_err(bad)?),
            _ => return Err(bad(arg.unexpected())),
        }
    }
    let models = match models_flag.is_empty() {
        true => env("CENSORIA_MODEL").map(|v| vec![v.to_string_lossy().into_owned()]),
        false => Some(models_flag),
    };
    o.models = split_names(models.unwrap_or_default());
    if o.concurrency == 0 || o.sessions.sessions == 0 {
        return Err(Error::new(
            ERR_INVALID_CONFIG,
            "--concurrency and --sessions must be at least 1",
        ));
    }
    Ok(o)
}

/// Splits comma-separated model names and drops empty ones.
fn split_names(values: Vec<String>) -> Vec<String> {
    values
        .iter()
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(String::from)
        .collect()
}

/// ./models when it exists, else models/ next to the binary (as in a release archive).
fn default_models_dir() -> PathBuf {
    let cwd = PathBuf::from("models");
    if cwd.is_dir() {
        return cwd;
    }
    exe_dir()
        .map(|d| d.join("models"))
        .filter(|d| d.is_dir())
        .unwrap_or(cwd)
}

/// Directory of the running binary, with symlinks resolved (an install links the binary
/// into a bin directory; the library and models stay next to the real file).
pub fn exe_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    exe.parent().map(Path::to_path_buf)
}
