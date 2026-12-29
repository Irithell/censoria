//! `censoria worker`: line-delimited JSON over stdin/stdout.
//!
//! One reader thread feeds a bounded queue; `--concurrency` threads decode,
//! preprocess and classify; stdout writes are serialized. Each model has one
//! session behind a mutex (see `Model::run`), loaded on first use.
//!
//! Shutdown: EOF on stdin drains every request already read. The first SIGINT or
//! SIGTERM answers queued requests with `ERR_SHUTTING_DOWN` and gives running ones
//! `--shutdown-timeout-ms`; then, or on a second signal, the requests still pending
//! get `ERR_SHUTTING_DOWN` and the process exits (1 if any request got it, else 0).

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};

use crate::classify::{check_size, classify_image, init_runtime, model_names, read_input, too_big};
use crate::config::{Combine, Opts};
use crate::errors::{Error, Result, ERR_INVALID_INPUT, ERR_INVALID_REQUEST, ERR_SHUTTING_DOWN};
use crate::model::{Model, SessionConfig};
use crate::{fail, models_data, version_data, write_json};

struct State {
    env: ort::environment::Environment,
    models_dir: PathBuf,
    default_models: Vec<String>,
    default_combine: Combine,
    max_bytes: u64,
    sessions: SessionConfig,
    loaded: Mutex<HashMap<String, Arc<Model>>>,
}

impl State {
    /// Returns a model by its resolved name, loading it on first use.
    fn model(&self, name: &str) -> Result<Arc<Model>> {
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(m) = loaded.get(name) {
            return Ok(m.clone());
        }
        let m = Arc::new(Model::load(
            &self.env,
            &self.models_dir,
            name,
            self.sessions,
        )?);
        loaded.insert(name.to_string(), m.clone());
        Ok(m)
    }

    /// The request's `model` or `models`, else the defaults from the flags, resolved.
    fn request_models(&self, req: &Value) -> Result<Vec<String>> {
        let bad = |msg: &str| Error::new(ERR_INVALID_REQUEST, msg);
        let names = match (req.get("model"), req.get("models")) {
            (Some(_), Some(_)) => return Err(bad("send model or models, not both")),
            (Some(_), None) => str_field(req, "model")?
                .map(String::from)
                .into_iter()
                .collect(),
            (None, Some(Value::Array(list))) if !list.is_empty() => list
                .iter()
                .map(|v| v.as_str().map(String::from))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| bad("models must be an array of model names"))?,
            (None, Some(_)) => return Err(bad("models must be a non-empty array of model names")),
            (None, None) => Vec::new(),
        };
        let names = if names.is_empty() {
            &self.default_models
        } else {
            &names
        };
        model_names(&self.models_dir, names)
    }
}

/// Requests read but not yet answered, and the one stdout writer. Every response goes
/// through `answer`, so a request is answered exactly once, by a worker or by the shutdown.
struct Shared {
    out: Mutex<Box<dyn Write + Send>>,
    pending: Mutex<BTreeMap<u64, Arc<Vec<u8>>>>,
    stopping: AtomicBool,
    force: AtomicBool,
    refused: AtomicBool,
}

impl Shared {
    fn new(out: Box<dyn Write + Send>) -> Self {
        Shared {
            out: Mutex::new(out),
            pending: Mutex::new(BTreeMap::new()),
            stopping: AtomicBool::new(false),
            force: AtomicBool::new(false),
            refused: AtomicBool::new(false),
        }
    }

    fn write(out: &mut dyn Write, v: &Value) {
        let _ = write_json(out, v, false);
        let _ = out.flush();
    }

    /// A response without a request (unreadable input, oversized line).
    fn write_unsolicited(&self, v: &Value) {
        Self::write(&mut **self.out.lock().unwrap_or_else(|e| e.into_inner()), v);
    }

    /// Writes the response of request `seq` unless the shutdown already answered it.
    fn answer(&self, seq: u64, v: &Value) {
        let mut out = self.out.lock().unwrap_or_else(|e| e.into_inner());
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if pending.remove(&seq).is_some() {
            if v["error"]["code"] == ERR_SHUTTING_DOWN {
                self.refused.store(true, Ordering::Relaxed);
            }
            Self::write(&mut **out, v);
        }
    }

    fn idle(&self) -> bool {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    /// Answers every pending request with `ERR_SHUTTING_DOWN` and returns the exit code.
    /// Holds the stdout lock afterwards, so nothing is written after it.
    fn finish(&self) -> (i32, std::sync::MutexGuard<'_, Box<dyn Write + Send>>) {
        let mut out = self.out.lock().unwrap_or_else(|e| e.into_inner());
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        for line in std::mem::take(&mut *pending).into_values() {
            self.refused.store(true, Ordering::Relaxed);
            Self::write(&mut **out, &shutting_down(&line));
        }
        (self.refused.load(Ordering::Relaxed) as i32, out)
    }
}

/// `ERR_SHUTTING_DOWN` for a request line, with its `id` when the line has one.
fn shutting_down(line: &[u8]) -> Value {
    let id = serde_json::from_slice::<Value>(line)
        .ok()
        .and_then(|v| v.get("id").cloned());
    error_response(
        id,
        &Error::new(ERR_SHUTTING_DOWN, "the worker is shutting down"),
    )
}

/// Runs the shutdown on the first signal; a second one cuts the wait short.
fn install_signal_handler(shared: &Arc<Shared>, timeout: Option<Duration>) {
    let shared = shared.clone();
    let signals = AtomicUsize::new(0);
    // without a handler the worker still runs; a signal then just ends the process
    let _ = ctrlc::set_handler(move || {
        if signals.fetch_add(1, Ordering::SeqCst) > 0 {
            shared.force.store(true, Ordering::SeqCst);
            return;
        }
        shared.stopping.store(true, Ordering::SeqCst);
        let shared = shared.clone();
        // the handler thread must stay free to see the second signal
        std::thread::spawn(move || {
            let deadline = timeout.map(|t| Instant::now() + t);
            // shortcut: polls every 10 ms; a condvar would wake at once, not worth it here
            while !shared.idle()
                && !shared.force.load(Ordering::SeqCst)
                && deadline.is_none_or(|d| Instant::now() < d)
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            let (code, _out) = shared.finish();
            std::process::exit(code);
        });
    });
}

pub fn run(o: &Opts) -> i32 {
    let env = match init_runtime(&o.ort_lib) {
        Ok(e) => e,
        Err(e) => return fail(&e),
    };
    let state = State {
        env,
        models_dir: o.models_dir.clone(),
        default_models: o.models.clone(),
        default_combine: o.combine,
        max_bytes: o.max_bytes,
        sessions: o.sessions,
        loaded: Mutex::new(HashMap::new()),
    };
    // a request carries at most max_bytes as Base64 plus the JSON around it
    let line_limit = match o.max_bytes {
        0 => u64::MAX - 1,
        n => n.saturating_mul(4) / 3 + 4096,
    };
    let shared = Arc::new(Shared::new(Box::new(std::io::stdout())));
    install_signal_handler(
        &shared,
        (o.shutdown_timeout_ms > 0).then(|| Duration::from_millis(o.shutdown_timeout_ms)),
    );
    let write = |v: &Value| shared.write_unsolicited(v);
    let (tx, rx) = mpsc::sync_channel::<(u64, Arc<Vec<u8>>)>(o.concurrency);
    let rx = Mutex::new(rx);

    std::thread::scope(|s| {
        for _ in 0..o.concurrency {
            s.spawn(|| loop {
                let next = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                match next {
                    Ok((seq, line)) if shared.stopping.load(Ordering::SeqCst) => {
                        shared.answer(seq, &shutting_down(&line))
                    }
                    Ok((seq, line)) => shared.answer(seq, &handle(&state, &line)),
                    Err(_) => break, // reader finished and the queue is drained
                }
            });
        }
        let mut stdin = std::io::stdin().lock();
        let mut seq = 0u64;
        loop {
            let mut line = Vec::new();
            match (&mut stdin)
                .take(line_limit + 1)
                .read_until(b'\n', &mut line)
            {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) => {
                    write(&error_response(None, &Error::new(ERR_INVALID_REQUEST, e)));
                    break;
                }
            }
            if line.len() as u64 > line_limit && line.last() != Some(&b'\n') {
                write(&error_response(
                    None,
                    &Error::new(
                        ERR_INVALID_REQUEST,
                        format!("request line longer than {line_limit} bytes"),
                    ),
                ));
                if !skip_line(&mut stdin) {
                    break;
                }
                continue;
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let line = Arc::new(line);
            seq += 1;
            shared
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(seq, line.clone());
            if tx.send((seq, line)).is_err() {
                break;
            }
        }
        drop(tx);
    });
    0
}

/// Discards input up to and including the next newline. Returns false at EOF.
fn skip_line(r: &mut impl BufRead) -> bool {
    loop {
        let buf = match r.fill_buf() {
            Ok([]) | Err(_) => return false,
            Ok(b) => b,
        };
        if let Some(i) = buf.iter().position(|&c| c == b'\n') {
            r.consume(i + 1);
            return true;
        }
        let n = buf.len();
        r.consume(n);
    }
}

fn error_response(id: Option<Value>, e: &Error) -> Value {
    let mut v = json!({ "ok": false, "error": e.to_json() });
    if let Some(id) = id {
        v["id"] = id;
    }
    v
}

fn handle(state: &State, line: &[u8]) -> Value {
    let req: Value = match serde_json::from_slice(line) {
        Ok(v @ Value::Object(_)) => v,
        Ok(_) => {
            return error_response(
                None,
                &Error::new(ERR_INVALID_REQUEST, "request must be a JSON object"),
            )
        }
        Err(e) => {
            return error_response(
                None,
                &Error::new(ERR_INVALID_REQUEST, format!("malformed JSON: {e}")),
            )
        }
    };
    let id = req.get("id").cloned();
    match dispatch(state, &req) {
        Ok(data) => {
            let mut v = json!({ "ok": true, "data": data });
            if let Some(id) = id {
                v["id"] = id;
            }
            v
        }
        Err(e) => error_response(id, &e),
    }
}

fn str_field<'a>(req: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match req.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(Error::new(
            ERR_INVALID_REQUEST,
            format!("{key} must be a string"),
        )),
    }
}

fn dispatch(state: &State, req: &Value) -> Result<Value> {
    match str_field(req, "op")? {
        Some("classify") => {
            // load the model first, so a first-use load is not counted as decode time
            let models = state
                .request_models(req)?
                .iter()
                .map(|name| state.model(name))
                .collect::<Result<Vec<_>>>()?;
            let combine = match str_field(req, "combine")? {
                Some(c) => Combine::parse(c)?,
                None => state.default_combine,
            };
            let start = Instant::now();
            let bytes = match (
                str_field(req, "file_path")?,
                str_field(req, "image_base64")?,
            ) {
                (Some(_), Some(_)) => {
                    return Err(Error::new(
                        ERR_INVALID_REQUEST,
                        "send file_path or image_base64, not both",
                    ))
                }
                (None, None) => {
                    return Err(Error::new(
                        ERR_INVALID_REQUEST,
                        "classify needs file_path or image_base64",
                    ))
                }
                (Some("-"), None) => {
                    return Err(Error::new(
                        ERR_INVALID_REQUEST,
                        "file_path - (stdin) is not available in the worker",
                    ))
                }
                (Some(path), None) => read_input(path, state.max_bytes)?,
                (None, Some(b64)) => decode_base64(b64, state.max_bytes)?,
            };
            let models: Vec<&Model> = models.iter().map(|m| m.as_ref()).collect();
            classify_image(&models, combine, &bytes, start)
        }
        Some("models") => models_data(&state.models_dir),
        Some("version") => Ok(version_data()),
        Some("ping") => Ok(json!({ "pong": true })),
        Some(other) => Err(Error::new(
            ERR_INVALID_REQUEST,
            format!("unknown op {other:?} (ops: classify, models, version, ping)"),
        )),
        None => Err(Error::new(ERR_INVALID_REQUEST, "missing op")),
    }
}

/// Decodes standard padded Base64, refusing inputs that decode above `max_bytes`.
fn decode_base64(b64: &str, max_bytes: u64) -> Result<Vec<u8>> {
    if max_bytes > 0 && (b64.len() as u64) / 4 * 3 > max_bytes + 3 {
        return Err(too_big("image_base64", max_bytes));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| {
            Error::new(
                ERR_INVALID_INPUT,
                format!("image_base64 is not standard padded Base64: {e}"),
            )
        })?;
    check_size("image_base64", &bytes, max_bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::ERR_INVALID_INPUT;

    #[test]
    fn base64_limits_and_errors() {
        assert_eq!(decode_base64("aGVsbG8=", 0).unwrap(), b"hello");
        assert_eq!(
            decode_base64("aGVsbG8=", 4).unwrap_err().code,
            ERR_INVALID_INPUT
        );
        assert_eq!(
            decode_base64("aGVsbG8", 0).unwrap_err().code,
            ERR_INVALID_INPUT
        ); // unpadded
        assert_eq!(
            decode_base64("aGVs-G8=", 0).unwrap_err().code,
            ERR_INVALID_INPUT
        ); // URL-safe
        assert_eq!(decode_base64("", 0).unwrap_err().code, ERR_INVALID_INPUT); // empty
    }

    /// A `Write` whose bytes the test can read after handing it to `Shared`.
    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn lines(sink: &Sink) -> Vec<Value> {
        String::from_utf8(sink.0.lock().unwrap().clone())
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn every_request_is_answered_once() {
        let sink = Sink::default();
        let shared = Shared::new(Box::new(sink.clone()));
        for (seq, line) in [
            (1, &br#"{"id":"a","op":"ping"}"#[..]),
            (2, br#"{"id":7,"op":"ping"}"#),
            (3, b"not json"),
        ] {
            shared
                .pending
                .lock()
                .unwrap()
                .insert(seq, Arc::new(line.to_vec()));
        }
        shared.answer(1, &json!({"ok": true, "id": "a"}));
        shared.answer(1, &json!({"ok": true, "id": "a"})); // already answered: dropped
        assert!(!shared.idle());
        let (code, out) = shared.finish();
        drop(out);
        shared.answer(2, &json!({"ok": true, "id": 7})); // finished after the shutdown: dropped
        assert_eq!(code, 1);
        let got = lines(&sink);
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(got[0]["ok"], true);
        assert_eq!(got[1]["id"], 7);
        assert_eq!(got[1]["error"]["code"], ERR_SHUTTING_DOWN);
        assert!(got[2].get("id").is_none());
        assert_eq!(got[2]["error"]["code"], ERR_SHUTTING_DOWN);
    }

    #[test]
    fn shutdown_with_nothing_pending_exits_zero() {
        let shared = Shared::new(Box::new(Sink::default()));
        shared
            .pending
            .lock()
            .unwrap()
            .insert(1, Arc::new(b"{}".to_vec()));
        shared.answer(1, &json!({"ok": true}));
        assert_eq!(shared.finish().0, 0);
    }

    #[test]
    fn skip_line_consumes_through_newline() {
        let mut r = std::io::Cursor::new(b"aaaa\nbb".to_vec());
        assert!(skip_line(&mut r));
        let mut rest = String::new();
        r.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "bb");
        assert!(!skip_line(&mut std::io::Cursor::new(
            b"no newline".to_vec()
        )));
    }
}
