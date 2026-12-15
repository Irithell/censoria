//! censoria: CLI subcommand dispatch.

mod errors;
mod model;
mod preprocess;
mod worker;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{json, Map, Value};

use errors::{
    Error, Result, ERR_INVALID_CONFIG, ERR_INVALID_INPUT, ERR_INVALID_REQUEST, ERR_RUNTIME_MISSING,
};
use model::{Model, SessionConfig};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const ORT_API: u32 = 31;
const DEFAULT_MAX_BYTES: u64 = 26_214_400;

#[cfg(target_os = "windows")]
const ORT_LIB_NAME: &str = "onnxruntime.dll";
#[cfg(target_os = "macos")]
const ORT_LIB_NAME: &str = "libonnxruntime.dylib";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const ORT_LIB_NAME: &str = "libonnxruntime.so";

const USAGE: &str = "\
censoria classify [--models-dir <dir>] [--model <name>] [--ort-lib <path>] [--max-bytes <n>] <file | ->...
censoria worker   [--models-dir <dir>] [--model <name>] [--ort-lib <path>] [--max-bytes <n>] [--concurrency <n>]
                  [--sessions <n>] [--intra-threads <n>]
censoria models   [--models-dir <dir>]
censoria version

Flags (environment variable in parentheses; the flag wins):
  --models-dir <dir>   directory with one <name>/model.json + model.onnx per model (CENSORIA_MODELS_DIR, default ./models)
  --model <name>       model to use; required when the directory has more than one (CENSORIA_MODEL)
  --ort-lib <path>     ONNX Runtime library (ORT_DYLIB_PATH, default: next to the censoria binary)
  --max-bytes <n>      largest accepted input file, 0 = unlimited (CENSORIA_MAX_BYTES, default 26214400)
  --concurrency <n>    worker requests processed at once (CENSORIA_CONCURRENCY, default: number of CPUs)
  --sessions <n>       ONNX Runtime sessions per model (CENSORIA_SESSIONS, default 1)
  --intra-threads <n>  ONNX Runtime threads per session, 0 = runtime default (CENSORIA_INTRA_THREADS, default 0)
";

pub(crate) struct Opts {
    models_dir: PathBuf,
    model: Option<String>,
    ort_lib: Option<PathBuf>,
    max_bytes: u64,
    concurrency: usize,
    sessions: SessionConfig,
    files: Vec<String>,
}

fn main() {
    std::process::exit(run());
}

fn print_line(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
}

fn fail(e: &Error) -> i32 {
    print_line(&json!({ "ok": false, "error": e.to_json() }));
    1
}

fn run() -> i32 {
    let mut parser = lexopt::Parser::from_env();
    let cmd = match parser.next() {
        Ok(Some(lexopt::Arg::Value(v))) => v.to_string_lossy().into_owned(),
        Ok(Some(lexopt::Arg::Short('h') | lexopt::Arg::Long("help"))) | Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Ok(Some(lexopt::Arg::Long("version"))) => "version".into(),
        Ok(Some(arg)) => return fail(&Error::new(ERR_INVALID_REQUEST, arg.unexpected())),
        Err(e) => return fail(&Error::new(ERR_INVALID_REQUEST, e)),
    };
    let opts = match parse_opts(&mut parser) {
        Ok(Some(o)) => o,
        Ok(None) => {
            print!("{USAGE}");
            return 0;
        }
        Err(e) => return fail(&e),
    };
    match cmd.as_str() {
        "classify" => classify(&opts),
        "worker" => worker::run(&opts),
        "models" => match models_data(&opts.models_dir) {
            Ok(data) => {
                print_line(&json!({ "ok": true, "data": data }));
                0
            }
            Err(e) => fail(&e),
        },
        "version" => {
            print_line(&json!({ "ok": true, "data": version_data() }));
            0
        }
        "help" => {
            print!("{USAGE}");
            0
        }
        other => fail(&Error::new(
            ERR_INVALID_REQUEST,
            format!("unknown command {other:?}"),
        )),
    }
}

/// Parses flags and positional files. Returns None when help was requested.
fn parse_opts(parser: &mut lexopt::Parser) -> Result<Option<Opts>> {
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
    let mut o = Opts {
        models_dir: env("CENSORIA_MODELS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "models".into()),
        model: env("CENSORIA_MODEL").map(|v| v.to_string_lossy().into_owned()),
        ort_lib: env("ORT_DYLIB_PATH").map(PathBuf::from),
        max_bytes: env_num("CENSORIA_MAX_BYTES", DEFAULT_MAX_BYTES)?,
        concurrency: env_num("CENSORIA_CONCURRENCY", cpus)? as usize,
        sessions: SessionConfig {
            sessions: env_num("CENSORIA_SESSIONS", 1)? as usize,
            intra_threads: env_num("CENSORIA_INTRA_THREADS", 0)? as usize,
        },
        files: Vec::new(),
    };
    while let Some(arg) = parser.next().map_err(bad)? {
        match arg {
            Long("models-dir") => o.models_dir = parser.value().map_err(bad)?.into(),
            Long("model") => o.model = Some(parser.value().map_err(bad)?.string().map_err(bad)?),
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
            Short('h') | Long("help") => return Ok(None),
            Value(v) => o.files.push(v.string().map_err(bad)?),
            _ => return Err(bad(arg.unexpected())),
        }
    }
    if o.concurrency == 0 || o.sessions.sessions == 0 {
        return Err(Error::new(
            ERR_INVALID_CONFIG,
            "--concurrency and --sessions must be at least 1",
        ));
    }
    Ok(Some(o))
}

/// Finds the ONNX Runtime library: --ort-lib / ORT_DYLIB_PATH, else next to the binary.
fn resolve_ort_lib(flag: &Option<PathBuf>) -> Result<PathBuf> {
    let path = match flag {
        Some(p) => p.clone(),
        None => std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join(ORT_LIB_NAME)))
            .unwrap_or_else(|| ORT_LIB_NAME.into()),
    };
    if !path.is_file() {
        return Err(Error::new(
            ERR_RUNTIME_MISSING,
            format!(
                "ONNX Runtime library not found at {} (set --ort-lib or ORT_DYLIB_PATH)",
                path.display()
            ),
        ));
    }
    Ok(path)
}

fn init_runtime(flag: &Option<PathBuf>) -> Result<ort::environment::Environment> {
    let path = resolve_ort_lib(flag)?;
    let fail = |e: &dyn std::fmt::Display| {
        Error::new(ERR_RUNTIME_MISSING, format!("{}: {e}", path.display()))
    };
    ort::init_from(&path)
        .map_err(|e| fail(&e))?
        .with_name("censoria")
        .build()
        .map_err(|e| fail(&e))
}

/// Picks the model name: the requested one, or the only model in the directory.
fn choose_model(dir: &Path, requested: Option<&str>) -> Result<String> {
    let names = model::list_dirs(dir)?;
    let shown = dir.display();
    match requested {
        Some(m) if names.iter().any(|n| n == m) => Ok(m.to_string()),
        Some(m) => Err(Error::new(
            ERR_INVALID_CONFIG,
            format!(
                "model {m:?} not found in {shown}; available: {}",
                names.join(", ")
            ),
        )),
        None if names.len() == 1 => Ok(names[0].clone()),
        None if names.is_empty() => Err(Error::new(
            ERR_INVALID_CONFIG,
            format!("no models in {shown}"),
        )),
        None => Err(Error::new(
            ERR_INVALID_CONFIG,
            format!(
                "several models in {shown}, choose one with --model: {}",
                names.join(", ")
            ),
        )),
    }
}

fn classify(o: &Opts) -> i32 {
    if o.files.is_empty() {
        return fail(&Error::new(
            ERR_INVALID_REQUEST,
            "classify needs at least one file or -",
        ));
    }
    let model = match choose_model(&o.models_dir, o.model.as_deref()).and_then(|name| {
        init_runtime(&o.ort_lib).and_then(|env| Model::load(&env, &o.models_dir, &name, o.sessions))
    }) {
        Ok(m) => m,
        Err(e) => return fail(&e),
    };
    let mut code = 0;
    for file in &o.files {
        let start = Instant::now();
        let result =
            read_input(file, o.max_bytes).and_then(|bytes| classify_bytes(&model, &bytes, start));
        let line = match result {
            Ok(data) => json!({ "file": file, "ok": true, "data": data }),
            Err(e) => {
                code = 1;
                json!({ "file": file, "ok": false, "error": e.to_json() })
            }
        };
        print_line(&line);
    }
    code
}

/// Reads a file (or stdin for `-`) up to `max_bytes` (0 = unlimited).
fn read_input(file: &str, max_bytes: u64) -> Result<Vec<u8>> {
    let limit = if max_bytes == 0 { u64::MAX } else { max_bytes };
    let mut bytes = Vec::new();
    let read = if file == "-" {
        std::io::stdin()
            .lock()
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
    } else {
        let f = std::fs::File::open(file)
            .map_err(|e| Error::new(ERR_INVALID_INPUT, format!("{file}: {e}")))?;
        if f.metadata().map(|m| m.len() > limit).unwrap_or(false) {
            return Err(too_big(file, max_bytes));
        }
        f.take(limit.saturating_add(1)).read_to_end(&mut bytes)
    };
    read.map_err(|e| Error::new(ERR_INVALID_INPUT, format!("{file}: {e}")))?;
    check_size(file, &bytes, max_bytes)?;
    Ok(bytes)
}

fn too_big(what: &str, max_bytes: u64) -> Error {
    Error::new(
        ERR_INVALID_INPUT,
        format!("{what} is larger than --max-bytes ({max_bytes})"),
    )
}

/// Rejects empty inputs and inputs above `max_bytes` (0 = unlimited).
fn check_size(what: &str, bytes: &[u8], max_bytes: u64) -> Result<()> {
    if max_bytes > 0 && bytes.len() as u64 > max_bytes {
        return Err(too_big(what, max_bytes));
    }
    if bytes.is_empty() {
        return Err(Error::new(ERR_INVALID_INPUT, format!("{what} is empty")));
    }
    Ok(())
}

fn ms(secs: f64) -> f64 {
    (secs * 1e5).round() / 100.0
}

fn round6(x: f32) -> f64 {
    (x as f64 * 1e6).round() / 1e6
}

/// Decodes, preprocesses and classifies one image. `start` is when reading began.
fn classify_bytes(model: &Model, bytes: &[u8], start: Instant) -> Result<Value> {
    let img = preprocess::decode(bytes)?;
    let t_decode = start.elapsed().as_secs_f64();

    let t = Instant::now();
    let (shape, data) = preprocess::to_tensor(&img, &model.spec.input);
    let t_pre = t.elapsed().as_secs_f64();

    let t = Instant::now();
    let (raw, wait) = model.run(shape, data)?;
    let (scores, nsfw) = model.spec.postprocess(&raw)?;
    let t_inf = t.elapsed().as_secs_f64() - wait;

    let scores: Map<String, Value> = scores
        .into_iter()
        .map(|(l, s)| (l, json!(round6(s))))
        .collect();
    Ok(json!({
        "model": model.spec.name,
        "scores": scores,
        "nsfw_score": round6(nsfw),
        "image": { "width": img.width(), "height": img.height() },
        "timings_ms": {
            "decode": ms(t_decode), "preprocess": ms(t_pre), "wait": ms(wait),
            "inference": ms(t_inf), "total": ms(start.elapsed().as_secs_f64()),
        },
    }))
}

fn models_data(dir: &Path) -> Result<Value> {
    let list: Vec<Value> = model::list_dirs(dir)?
        .iter()
        .map(|name| match model::read_spec(dir, name) {
            Ok(s) => json!({
                "name": name, "valid": true, "kind": s.kind, "labels": s.labels, "positive": s.positive,
                "onnx_present": dir.join(name).join(model::MODEL_FILE).is_file(),
                "source": s.source,
            }),
            Err(e) => json!({ "name": name, "valid": false, "error": e.to_json() }),
        })
        .collect();
    Ok(json!({ "models_dir": dir.display().to_string(), "models": list }))
}

fn version_data() -> Value {
    json!({ "version": VERSION, "ort_api": ORT_API })
}
