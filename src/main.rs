//! censoria: CLI subcommand dispatch.

mod classify;
mod config;
mod errors;
mod model;
mod preprocess;
mod update;
mod worker;

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};

use errors::{Error, Result, ERR_INVALID_REQUEST};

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
    let opts = match config::parse_opts(&mut parser) {
        Ok(Some(o)) => o,
        Ok(None) => {
            print_help();
            return 0;
        }
        Err(e) => return fail(&e),
    };
    match cmd.as_str() {
        "classify" => classify::run(&opts),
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

fn models_data(dir: &Path) -> Result<Value> {
    let list: Vec<Value> = model::list_dirs(dir)?
        .iter()
        .map(|name| match model::read_spec(dir, name) {
            Ok(s) => json!({
                "name": name, "valid": true, "kind": s.kind, "labels": s.labels,
                "positive": s.categories.get(model::NSFW), "categories": s.categories,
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
