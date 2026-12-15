//! `censoria worker`: line-delimited JSON over stdin/stdout.
//!
//! One reader thread feeds a bounded queue; `--concurrency` threads decode,
//! preprocess and classify; stdout writes are serialized. Each model has one
//! session behind a mutex (see `Model::run`), loaded on first use.

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::errors::{Error, Result, ERR_INVALID_INPUT, ERR_INVALID_REQUEST};
use crate::model::{Model, SessionConfig};
use crate::{
    check_size, classify_image, fail, init_runtime, model_names, models_data, read_input, too_big,
    version_data, Combine, Opts,
};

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
    let out = Mutex::new(std::io::stdout());
    let write = |v: &Value| {
        let mut out = out.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(out, "{v}");
        let _ = out.flush();
    };
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(o.concurrency);
    let rx = Mutex::new(rx);

    std::thread::scope(|s| {
        for _ in 0..o.concurrency {
            s.spawn(|| loop {
                let next = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                match next {
                    Ok(line) => write(&handle(&state, &line)),
                    Err(_) => break, // reader finished and the queue is drained
                }
            });
        }
        let mut stdin = std::io::stdin().lock();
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
            if tx.send(line).is_err() {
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
