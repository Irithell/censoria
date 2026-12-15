//! censoria: CLI subcommand dispatch.

mod errors;
mod model;
mod preprocess;
mod update;
mod worker;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use image::RgbImage;

use serde_json::{json, Map, Value};

use errors::{
    Error, Result, ERR_INVALID_CONFIG, ERR_INVALID_INPUT, ERR_INVALID_REQUEST, ERR_RUNTIME_MISSING,
};
use model::{Model, SessionConfig};

/// The release tag, set by the release workflow; local builds are "dev" and never updated.
const VERSION_TAG: &str = match option_env!("CENSORIA_VERSION") {
    Some(v) => v,
    None => "dev",
};
const COMMIT: &str = match option_env!("CENSORIA_COMMIT") {
    Some(v) => v,
    None => "unknown",
};
const BUILT_AT: &str = match option_env!("CENSORIA_BUILT_AT") {
    Some(v) => v,
    None => "unknown",
};
const ORT_API: u32 = 31;
const DEFAULT_MAX_BYTES: u64 = 26_214_400;

#[cfg(target_os = "windows")]
const ORT_LIB_NAME: &str = "onnxruntime.dll";
#[cfg(target_os = "macos")]
const ORT_LIB_NAME: &str = "libonnxruntime.dylib";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const ORT_LIB_NAME: &str = "libonnxruntime.so";

const BANNER: &str = r"
                                       _
    ___  ___  _ __   ___   ___   _ __ (_)  __ _
   / __|/ _ \| '_ \ / __| / _ \ | '__|| | / _` |
  | (__|  __/| | | |\__ \| (_) || |   | || (_| |
   \___|\___||_| |_||___/ \___/ |_|   |_| \__,_|
";

const HELP: &str = "
USAGE:
    censoria <COMMAND> [FLAGS] [ARGS...]

COMMANDS:
    classify [flags] <file | ->...   Classify images and print one JSON result per image
    worker   [flags]                 Run persistent JSON-lines worker on stdin/stdout
    models   [flags]                 List the models found in the models directory
    update   [--check]               Download and install the latest release (--check only reports it)
    version                          Print version information as JSON
    help                             Print this help message

    Every command accepts every flag; flags that do not apply are ignored.

FLAGS:
    --models-dir <dir>      Models directory, one <name>/model.json + model.onnx each
                            (default: ./models, else models/ next to the binary)
    --model <name[,name]>   Model to run; repeatable or comma-separated to run several on each image.
                            Required when the directory has more than one model
    --combine <mode>        Combined nsfw_score of several models: mean, max, none (default: mean)
    --ort-lib <path>        ONNX Runtime library (default: next to the binary)
    --max-bytes <bytes>     Max input size in bytes, 0 for unlimited (default: 26214400)
    --concurrency <n>       Worker requests processed at once (default: CPU count)
    --sessions <n>          ONNX Runtime sessions per model (default: 1)
    --intra-threads <n>     ONNX Runtime threads per session, 0 for the runtime default (default: 0)
    --shutdown-timeout-ms <ms>
                            Worker: time running requests get after SIGINT/SIGTERM, 0 waits
                            indefinitely (default: 10000)
    --pretty                Pretty-print CLI JSON output (ignored in worker mode)
    --check                 update: only report whether a newer release exists
    -h, --help              Print this help message
    -v, --version           Print version information as JSON

ENVIRONMENT (the flag wins):
    CENSORIA_MODELS_DIR     --models-dir
    CENSORIA_MODEL          --model
    CENSORIA_COMBINE        --combine
    ORT_DYLIB_PATH          --ort-lib
    CENSORIA_MAX_BYTES      --max-bytes
    CENSORIA_CONCURRENCY    --concurrency
    CENSORIA_SESSIONS       --sessions
    CENSORIA_INTRA_THREADS  --intra-threads
    CENSORIA_SHUTDOWN_TIMEOUT_MS  --shutdown-timeout-ms
    GITHUB_TOKEN            update: token for the GitHub API (raises its rate limit)
    HTTPS_PROXY, NO_PROXY   update: proxy for the downloads
    SSL_CERT_FILE           update: CA bundle replacing the built-in root certificates

EXAMPLES:
    censoria classify ./photo.jpg
    censoria classify --model open-nsfw,marqo-384 --combine max ./a.jpg ./b.png
    cat ./photo.jpg | censoria classify --model open-nsfw --pretty -
    censoria worker --model open-nsfw --concurrency 4
    censoria models --pretty
    censoria update --check
";

fn print_help() {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    print!("{BANNER}\ncensoria - NSFW Image Classification with Pluggable ONNX Models\nVersion: {VERSION_TAG} ({os}/{arch})\n{HELP}");
}

/// How several models' nsfw_score become one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Combine {
    Mean,
    Max,
    None,
}

impl Combine {
    fn parse(s: &str) -> Result<Combine> {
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

    fn name(self) -> &'static str {
        match self {
            Combine::Mean => "mean",
            Combine::Max => "max",
            Combine::None => "none",
        }
    }
}

pub(crate) struct Opts {
    models_dir: PathBuf,
    models: Vec<String>,
    combine: Combine,
    ort_lib: Option<PathBuf>,
    max_bytes: u64,
    concurrency: usize,
    sessions: SessionConfig,
    shutdown_timeout_ms: u64,
    files: Vec<String>,
    check: bool,
}

/// Set by --pretty; only the CLI's print_line reads it, the worker writes its own lines.
static PRETTY: AtomicBool = AtomicBool::new(false);

fn main() {
    std::process::exit(run());
}

fn print_line(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = if PRETTY.load(Ordering::Relaxed) {
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(v).unwrap_or_default()
        )
    } else {
        writeln!(out, "{v}")
    };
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
            print_help();
            return 0;
        }
        Ok(Some(lexopt::Arg::Short('v') | lexopt::Arg::Long("version"))) => "version".into(),
        Ok(Some(arg)) => return fail(&Error::new(ERR_INVALID_REQUEST, arg.unexpected())),
        Err(e) => return fail(&Error::new(ERR_INVALID_REQUEST, e)),
    };
    let opts = match parse_opts(&mut parser) {
        Ok(Some(o)) => o,
        Ok(None) => {
            print_help();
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
        "update" => match update::run(opts.check) {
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
            print_help();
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
            Short('h') | Long("help") => return Ok(None),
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
    Ok(Some(o))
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
fn exe_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    exe.parent().map(Path::to_path_buf)
}

/// Release archive name of this build, as in `censoria-<platform>.tar.gz`.
pub(crate) fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        arch => arch,
    };
    format!("{os}-{arch}")
}

/// Finds the ONNX Runtime library: --ort-lib / ORT_DYLIB_PATH, else next to the binary.
fn resolve_ort_lib(flag: &Option<PathBuf>) -> Result<PathBuf> {
    let path = match flag {
        Some(p) => p.clone(),
        None => exe_dir()
            .map(|d| d.join(ORT_LIB_NAME))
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
                "several models in {shown}, choose with --model: {}",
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
    let models = match model_names(&o.models_dir, &o.models).and_then(|names| {
        let env = init_runtime(&o.ort_lib)?;
        names
            .iter()
            .map(|name| Model::load(&env, &o.models_dir, name, o.sessions))
            .collect::<Result<Vec<_>>>()
    }) {
        Ok(m) => m,
        Err(e) => return fail(&e),
    };
    let models: Vec<&Model> = models.iter().collect();
    let mut code = 0;
    for file in &o.files {
        let start = Instant::now();
        let result = read_input(file, o.max_bytes)
            .and_then(|bytes| classify_image(&models, o.combine, &bytes, start));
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

/// Resolves the models of a request: the given names, or the only model in the directory.
fn model_names(dir: &Path, requested: &[String]) -> Result<Vec<String>> {
    if requested.is_empty() {
        return Ok(vec![choose_model(dir, None)?]);
    }
    for (i, name) in requested.iter().enumerate() {
        if requested[..i].contains(name) {
            return Err(Error::new(
                ERR_INVALID_REQUEST,
                format!("model {name:?} is listed twice"),
            ));
        }
    }
    requested
        .iter()
        .map(|name| choose_model(dir, Some(name)))
        .collect()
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

/// Decodes one image and runs every model on it. `start` is when reading began.
/// One model gives the flat result; several give `results` plus the combined score.
fn classify_image(
    models: &[&Model],
    combine: Combine,
    bytes: &[u8],
    start: Instant,
) -> Result<Value> {
    let img = preprocess::decode(bytes)?;
    let decode = ms(start.elapsed().as_secs_f64());
    let mut results = Vec::with_capacity(models.len());
    let mut nsfw = Vec::with_capacity(models.len());
    for model in models {
        let (result, score) = run_model(model, &img)?;
        results.push(result);
        nsfw.push(score);
    }
    let image = json!({ "width": img.width(), "height": img.height() });
    let total = ms(start.elapsed().as_secs_f64());
    if let [v] = results.as_mut_slice() {
        v["image"] = image;
        v["timings_ms"]["decode"] = json!(decode);
        v["timings_ms"]["total"] = json!(total);
        return Ok(v.take());
    }
    let mut v = json!({
        "models": models.iter().map(|m| m.spec.name.as_str()).collect::<Vec<_>>(),
        "combine": combine.name(),
        "results": results,
        "image": image,
        "timings_ms": { "decode": decode, "total": total },
    });
    match combine {
        Combine::Mean => {
            v["nsfw_score"] = json!(round6(nsfw.iter().sum::<f32>() / nsfw.len() as f32))
        }
        Combine::Max => {
            v["nsfw_score"] = json!(round6(nsfw.iter().copied().fold(f32::MIN, f32::max)))
        }
        Combine::None => {}
    }
    Ok(v)
}

/// Preprocesses and classifies a decoded image with one model.
fn run_model(model: &Model, img: &RgbImage) -> Result<(Value, f32)> {
    let t = Instant::now();
    let (shape, data) = preprocess::to_tensor(img, &model.spec.input);
    let t_pre = t.elapsed().as_secs_f64();

    let t = Instant::now();
    let (raw, wait) = model.run(shape, data)?;
    let (scores, nsfw) = model.spec.postprocess(&raw)?;
    let t_inf = t.elapsed().as_secs_f64() - wait;

    let scores: Map<String, Value> = scores
        .into_iter()
        .map(|(l, s)| (l, json!(round6(s))))
        .collect();
    let result = json!({
        "model": model.spec.name,
        "scores": scores,
        "nsfw_score": round6(nsfw),
        "timings_ms": { "preprocess": ms(t_pre), "wait": ms(wait), "inference": ms(t_inf) },
    });
    Ok((result, nsfw))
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
    json!({
        "version": VERSION_TAG,
        "commit": COMMIT,
        "built_at": BUILT_AT,
        "rust_version": env!("CARGO_PKG_RUST_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "platform": platform(),
        "update_mode": "self",
        "ort_api": ORT_API,
    })
}
