//! censoria: CLI subcommand dispatch.

mod classify;
mod completions;
mod config;
mod errors;
mod model;
mod packages;
mod preprocess;
mod update;
mod worker;

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use serde_json::ser::{CompactFormatter, Formatter, PrettyFormatter, Serializer};
use serde_json::{json, Value};

use config::Opts;
use errors::{Error, Result, ERR_INVALID_CONFIG, ERR_INVALID_REQUEST, ERR_MODEL_INVALID};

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

/// Name, arguments, and description of every command and subcommand, in the order of the help
/// screen.
const COMMANDS: &[(&str, &str, &str)] = &[
    (
        "classify",
        "[flags] <file | dir | ->...",
        "Classify images and print one JSON result per image",
    ),
    (
        "worker",
        "[flags]",
        "Run persistent JSON-lines worker on stdin/stdout",
    ),
    (
        "models",
        "[flags]",
        "List the models found in the models directory",
    ),
    (
        "models available",
        "",
        "List the models that can be installed",
    ),
    ("models install", "<name>...", "Download and install models"),
    (
        "models update",
        "[--check] [name]...",
        "Update the installed models, or only the ones named",
    ),
    (
        "doctor",
        "[flags]",
        "Verify the ONNX Runtime library and load every model",
    ),
    (
        "update",
        "[--check]",
        "Download and install the latest release (--check only reports it)",
    ),
    (
        "completions",
        "<bash|zsh|fish>",
        "Print the shell completion script",
    ),
    ("version", "", "Print version information as JSON"),
    ("help", "", "Print this help message"),
];

/// Commands that use each flag, and its help text. `censoria <command> -h` prints the flags
/// of that command, and the completion scripts read the names from there.
const FLAGS: &[(&[&str], &str)] = &[
    (&["classify", "worker", "models", "doctor"], "    --models-dir <dir>      Models directory, one <name>/model.json + model.onnx each
                            (default: ./models, else models/ next to the binary)"),
    (&["classify", "worker"], "    --model <name[,name]>   Model to run; repeatable or comma-separated to run several on each image.
                            Required when the directory has more than one model"),
    (&["classify", "worker"], "    --combine <mode>        Combined category scores of several models: mean, max, none (default: mean)"),
    (&["classify"], "    --recursive             Include the subdirectories of a directory"),
    (&["classify", "worker", "doctor"], "    --ort-lib <path>        ONNX Runtime library (default: next to the binary)"),
    (&["classify", "worker"], "    --max-bytes <bytes>     Max input size in bytes, 0 for unlimited (default: 26214400)"),
    (&["worker"], "    --concurrency <n>       Worker requests processed at once (default: CPU count)"),
    (&["worker"], "    --sessions <n>          ONNX Runtime sessions per model (default: 1)"),
    (&["classify", "worker"], "    --intra-threads <n>     ONNX Runtime threads per session, 0 for the runtime default (default: 0)"),
    (&["worker"], "    --shutdown-timeout-ms <ms>
                            Worker: time running requests get after SIGINT/SIGTERM, 0 waits
                            indefinitely (default: 10000)"),
    (&["classify", "models", "doctor", "update", "version"], "    --pretty                Pretty-print CLI JSON output (ignored in worker mode)"),
    (&["update", "models"], "    --check                 update, models update: only report whether a newer version exists"),
    (&["models"], "    --force                 models install, models update: replace a model you edited"),
];

const HELP_END: &str =
    "    -h, --help              Print this help message, or the flags of a command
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
    CENSORIA_PRETTY         --pretty
    GITHUB_TOKEN            update: token for the GitHub API (raises its rate limit)
    HTTPS_PROXY, NO_PROXY   update: proxy for the downloads
    SSL_CERT_FILE           update: CA bundle replacing the built-in root certificates

EXAMPLES:
    censoria classify ./photo.jpg
    censoria classify --model open-nsfw,marqo-384 --combine max ./a.jpg ./b.png
    censoria classify --model open-nsfw --recursive ./inbox
    cat ./photo.jpg | censoria classify --model open-nsfw --pretty -
    censoria worker --model open-nsfw --concurrency 4
    censoria models --pretty
    censoria models install marqo-384
    censoria doctor
    censoria update --check
";

fn print_help() {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    println!("{BANNER}\ncensoria - NSFW Image Classification with Pluggable ONNX Models\nVersion: {VERSION_TAG} ({os}/{arch})\n");
    println!("USAGE:\n    censoria <COMMAND> [FLAGS] [ARGS...]\n\nCOMMANDS:");
    for (name, args, about) in COMMANDS {
        println!("    {:<40} {about}", format!("{name:<11} {args}"));
    }
    println!("\n    Run censoria <COMMAND> -h to list the flags of a command. Flags can also go before the command.\n\nFLAGS:");
    for (_, text) in FLAGS {
        println!("{text}");
    }
    print!("{HELP_END}");
}

/// Prints the usage, with the subcommands, and the flags of one command.
fn print_command_help(name: &str) {
    println!("USAGE:");
    let prefix = format!("{name} ");
    for (cmd, args, about) in COMMANDS {
        if *cmd == name || cmd.starts_with(&prefix) {
            println!(
                "    {}\n        {about}",
                format!("censoria {cmd} {args}").trim_end()
            );
        }
    }
    let mut flags = FLAGS
        .iter()
        .filter(|(cmds, _)| cmds.contains(&name))
        .peekable();
    if flags.peek().is_some() {
        println!("\nFLAGS:");
    }
    for (_, text) in flags {
        println!("{text}");
    }
}

/// Set by --pretty or CENSORIA_PRETTY; only the CLI's print_line reads it, the worker writes its own lines.
static PRETTY: AtomicBool = AtomicBool::new(false);

fn main() {
    std::process::exit(run());
}

/// serde_json's formatter, except that small numbers are written as 0.000001 and not 1e-6:
/// both are valid JSON, but text tools such as `sort -n` misread the second.
struct PlainDecimals<F>(F);

macro_rules! delegate {
    ($($name:ident($($arg:ident: $ty:ty),*)),* $(,)?) => {
        $(fn $name<W: ?Sized + Write>(&mut self, w: &mut W $(, $arg: $ty)*) -> std::io::Result<()> {
            self.0.$name(w $(, $arg)*)
        })*
    };
}

impl<F: Formatter> Formatter for PlainDecimals<F> {
    fn write_f64<W: ?Sized + Write>(&mut self, w: &mut W, v: f64) -> std::io::Result<()> {
        match v.abs() {
            small if small > 0.0 && small < 1e-4 => write!(w, "{v}"),
            _ => self.0.write_f64(w, v),
        }
    }
    delegate!(
        begin_array(),
        end_array(),
        begin_array_value(first: bool),
        end_array_value(),
        begin_object(),
        end_object(),
        begin_object_key(first: bool),
        end_object_key(),
        begin_object_value(),
        end_object_value(),
    );
}

/// Writes `v` and a newline.
fn write_json(out: &mut (impl Write + ?Sized), v: &Value, pretty: bool) -> std::io::Result<()> {
    if pretty {
        let f = PlainDecimals(PrettyFormatter::new());
        v.serialize(&mut Serializer::with_formatter(&mut *out, f))?;
    } else {
        let f = PlainDecimals(CompactFormatter);
        v.serialize(&mut Serializer::with_formatter(&mut *out, f))?;
    }
    writeln!(out)
}

fn print_line(v: &Value) {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let _ = write_json(&mut out, v, PRETTY.load(Ordering::Relaxed));
}

fn fail(e: &Error) -> i32 {
    print_line(&json!({ "ok": false, "error": e.to_json() }));
    1
}

fn run() -> i32 {
    // before the environment is read, so an invalid variable never hides the help
    match std::env::args_os().nth(1).as_deref().map(|a| a.to_str()) {
        None | Some(Some("-h" | "--help" | "help")) => {
            print_help();
            return 0;
        }
        _ => {}
    }
    let opts = match config::parse_opts(lexopt::Parser::from_env()) {
        Ok(o) => o,
        Err(e) => return fail(&e),
    };
    let Some((name, ..)) = COMMANDS.iter().find(|c| c.0 == opts.command) else {
        return fail(&Error::new(
            ERR_INVALID_REQUEST,
            match opts.command.as_str() {
                "" => "missing command; run censoria help".into(),
                other => format!("unknown command {other:?}"),
            },
        ));
    };
    if opts.help {
        print_command_help(name);
        return 0;
    }
    let data = match *name {
        "classify" => return classify::run(&opts),
        "worker" => return worker::run(&opts),
        "help" => {
            print_help();
            return 0;
        }
        "completions" => match completions::script(&opts.files) {
            Ok(script) => {
                print!("{script}");
                return 0;
            }
            Err(e) => Err(e),
        },
        "models" if !opts.files.is_empty() => return packages::run(&opts),
        "models" => models_data(&opts.models_dir),
        "doctor" => doctor(&opts),
        "update" => match opts.files.first() {
            Some(arg) => Err(Error::new(
                ERR_INVALID_REQUEST,
                format!("unexpected update argument {arg:?}"),
            )),
            None => update::run(opts.check),
        },
        _ => Ok(version_data()),
    };
    match data {
        Ok(data) => {
            print_line(&json!({ "ok": true, "data": data }));
            0
        }
        Err(e) => fail(&e),
    }
}

/// Loads the ONNX Runtime library and every model, one at a time. The first failure, in the
/// order runtime, models directory, models, is the error.
fn doctor(o: &Opts) -> Result<Value> {
    let runtime = classify::resolve_ort_lib(&o.ort_lib)?;
    let env = classify::init_runtime(&o.ort_lib)?;
    let names = model::list_dirs(&o.models_dir)?;
    if names.is_empty() {
        return Err(Error::new(
            ERR_INVALID_CONFIG,
            format!("no models in {}", o.models_dir.display()),
        ));
    }
    let mut models = Vec::new();
    let mut failed = Vec::new();
    for name in &names {
        match model::Model::load(&env, &o.models_dir, name, o.sessions) {
            Ok(m) => models.push(json!({ "name": name, "categories": m.spec.categories })),
            Err(e) => failed.push(e.message),
        }
    }
    if !failed.is_empty() {
        return Err(Error::new(
            ERR_MODEL_INVALID,
            format!(
                "{} of {} models failed: {}",
                failed.len(),
                names.len(),
                failed.join("; ")
            ),
        ));
    }
    let mut data = version_data();
    data["runtime_path"] = json!(runtime.display().to_string());
    data["models_dir"] = json!(o.models_dir.display().to_string());
    data["models"] = json!(models);
    Ok(data)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_numbers_have_no_exponent() {
        let v = json!({"a": 1e-6, "b": [9.5e-6, 1.0, 0.0, 0.997401], "c": 3, "d": "1e-6"});
        let text = |pretty| {
            let mut out = Vec::new();
            write_json(&mut out, &v, pretty).unwrap();
            String::from_utf8(out).unwrap()
        };
        assert_eq!(
            text(false),
            "{\"a\":0.000001,\"b\":[0.0000095,1.0,0.0,0.997401],\"c\":3,\"d\":\"1e-6\"}\n"
        );
        assert_eq!(
            text(true),
            serde_json::to_string_pretty(&v)
                .unwrap()
                .replace(": 1e-6", ": 0.000001")
                .replace("9.5e-6", "0.0000095")
                + "\n"
        );
    }
}
