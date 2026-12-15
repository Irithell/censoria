//! `model.json` parsing and validation, and the ONNX Runtime session around one model.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use ort::{environment::Environment, session::Session, value::Tensor};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::errors::{Error, Result, ERR_INFERENCE_FAILED, ERR_INVALID_CONFIG, ERR_MODEL_INVALID};

pub const SPEC_FILE: &str = "model.json";
pub const MODEL_FILE: &str = "model.onnx";
pub const SPEC_VERSION: u32 = 1;

#[derive(Debug, Clone, Deserialize)]
pub struct ModelSpec {
    /// Format version of model.json; only 1 exists.
    pub spec: u32,
    pub name: String,
    /// Hex SHA-256 of model.onnx; checked on load when present.
    #[serde(default)]
    pub sha256: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub source: Option<String>,
    pub input: InputSpec,
    pub output: OutputSpec,
    pub labels: Vec<String>,
    pub positive: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InputSpec {
    pub name: String,
    pub layout: Layout,
    pub resize: ResizeSpec,
    pub crop: CropSpec,
    pub channel_order: String,
    pub scale: f32,
    pub mean: Vec<f32>,
    pub std: Vec<f32>,
}

impl InputSpec {
    pub fn channel_order_bgr(&self) -> bool {
        self.channel_order == "BGR"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Layout {
    Nchw,
    Nhwc,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ResizeSpec {
    Exact {
        width: u32,
        height: u32,
        filter: Filter,
    },
    ShorterSide {
        size: u32,
        filter: Filter,
    },
}

impl ResizeSpec {
    pub fn filter(&self) -> Filter {
        match *self {
            ResizeSpec::Exact { filter, .. } | ResizeSpec::ShorterSide { filter, .. } => filter,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    Nearest,
    Bilinear,
    Bicubic,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct CropSpec {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OutputSpec {
    pub name: String,
    pub activation: Activation,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Activation {
    None,
    Softmax,
}

impl ModelSpec {
    /// Parses and validates a model.json document. `dir_name` must match `name`.
    pub fn parse(text: &str, dir_name: &str) -> Result<ModelSpec> {
        let spec: ModelSpec = serde_json::from_str(text)
            .map_err(|e| Error::new(ERR_MODEL_INVALID, format!("{SPEC_FILE}: {e}")))?;
        spec.validate(dir_name)?;
        Ok(spec)
    }

    fn validate(&self, dir_name: &str) -> Result<()> {
        let bad = |msg: String| {
            Err(Error::new(
                ERR_MODEL_INVALID,
                format!("{SPEC_FILE} of {dir_name}: {msg}"),
            ))
        };
        let i = &self.input;
        if self.spec != SPEC_VERSION {
            return bad(format!(
                "spec {} is not supported (supported: {SPEC_VERSION})",
                self.spec
            ));
        }
        if let Some(h) = &self.sha256 {
            if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                return bad("sha256 must be 64 hex characters".into());
            }
        }
        if self.name != dir_name {
            return bad(format!("name {:?} does not match its directory", self.name));
        }
        if self.kind != "classifier" {
            return bad(format!(
                "kind {:?} is not supported (supported: classifier)",
                self.kind
            ));
        }
        if i.channel_order != "RGB" && i.channel_order != "BGR" {
            return bad(format!(
                "channel_order {:?} must be RGB or BGR",
                i.channel_order
            ));
        }
        if i.mean.len() != 3 || i.std.len() != 3 {
            return bad("mean and std must have 3 values".into());
        }
        if i.std.iter().any(|s| !s.is_finite() || *s == 0.0)
            || !i.scale.is_finite()
            || i.scale <= 0.0
        {
            return bad("std must be finite and non-zero, scale finite and positive".into());
        }
        let (min_w, min_h) = match i.resize {
            ResizeSpec::Exact { width, height, .. } => (width, height),
            ResizeSpec::ShorterSide { size, .. } => (size, size),
        };
        if i.crop.width == 0 || i.crop.height == 0 || i.crop.width > min_w || i.crop.height > min_h
        {
            return bad(format!(
                "crop {}x{} must be non-zero and fit the resized image {min_w}x{min_h}",
                i.crop.width, i.crop.height
            ));
        }
        if self.labels.is_empty() {
            return bad("labels is empty".into());
        }
        for (n, l) in self.labels.iter().enumerate() {
            if self.labels[..n].contains(l) {
                return bad(format!("label {l:?} is repeated"));
            }
        }
        if self.positive.is_empty() {
            return bad("positive is empty".into());
        }
        if let Some(p) = self.positive.iter().find(|p| !self.labels.contains(p)) {
            return bad(format!("positive label {p:?} is not in labels"));
        }
        Ok(())
    }

    /// Turns the raw model output into `(label, score)` pairs and the summed positive score.
    pub fn postprocess(&self, raw: &[f32]) -> Result<(Vec<(String, f32)>, f32)> {
        if raw.len() != self.labels.len() {
            return Err(Error::new(
                ERR_INFERENCE_FAILED,
                format!(
                    "model returned {} values for {} labels",
                    raw.len(),
                    self.labels.len()
                ),
            ));
        }
        let probs = match self.output.activation {
            Activation::Softmax => softmax(raw),
            Activation::None => raw.to_vec(),
        };
        let nsfw = self
            .labels
            .iter()
            .zip(&probs)
            .filter(|(l, _)| self.positive.contains(l))
            .map(|(_, p)| p)
            .sum();
        Ok((self.labels.iter().cloned().zip(probs).collect(), nsfw))
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn softmax(v: &[f32]) -> Vec<f32> {
    let max = v.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let exp: Vec<f32> = v.iter().map(|x| (x - max).exp()).collect();
    let sum: f32 = exp.iter().sum();
    exp.into_iter().map(|e| e / sum).collect()
}

/// Model directory names under `dir` that contain a model.json, sorted.
pub fn list_dirs(dir: &Path) -> Result<Vec<String>> {
    let entries = std::fs::read_dir(dir).map_err(|e| {
        Error::new(
            ERR_INVALID_CONFIG,
            format!("models directory {}: {e}", dir.display()),
        )
    })?;
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join(SPEC_FILE).is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    Ok(names)
}

/// Reads and validates `<dir>/<name>/model.json`.
pub fn read_spec(dir: &Path, name: &str) -> Result<ModelSpec> {
    let path = dir.join(name).join(SPEC_FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::new(ERR_MODEL_INVALID, format!("{}: {e}", path.display())))?;
    ModelSpec::parse(&text, name)
}

/// How many sessions to open per model and how many ONNX Runtime intra-op threads each uses.
#[derive(Debug, Clone, Copy)]
pub struct SessionConfig {
    pub sessions: usize,
    /// 0 keeps the ONNX Runtime default (one thread per physical core).
    pub intra_threads: usize,
}

/// One loaded model: its spec and a pool of ONNX Runtime sessions.
/// `Session::run` needs `&mut`, so each session serves one call at a time.
pub struct Model {
    pub spec: ModelSpec,
    sessions: Vec<Mutex<Session>>,
    next: AtomicUsize,
}

impl Model {
    pub fn load(env: &Environment, dir: &Path, name: &str, cfg: SessionConfig) -> Result<Model> {
        let spec = read_spec(dir, name)?;
        let path = dir.join(name).join(MODEL_FILE);
        let invalid = |e: &dyn std::fmt::Display| {
            Error::new(ERR_MODEL_INVALID, format!("{}: {e}", path.display()))
        };
        let bytes = std::fs::read(&path).map_err(|e| invalid(&e))?;
        if let Some(expected) = &spec.sha256 {
            let actual = hex(&Sha256::digest(&bytes));
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(invalid(&format!(
                    "sha256 is {actual}, model.json expects {expected}"
                )));
            }
        }
        let mut sessions = Vec::with_capacity(cfg.sessions.max(1));
        for _ in 0..cfg.sessions.max(1) {
            let mut builder = Session::builder(env).map_err(|e| invalid(&e))?;
            if cfg.intra_threads > 0 {
                builder = builder
                    .with_intra_threads(cfg.intra_threads)
                    .map_err(|e| invalid(&e))?;
            }
            let session = builder
                .commit_from_memory(&bytes)
                .map_err(|e| invalid(&e))?;
            sessions.push(Mutex::new(session));
        }
        let first = sessions[0].lock().unwrap_or_else(|e| e.into_inner());
        if !first.inputs().iter().any(|o| o.name() == spec.input.name) {
            return Err(Error::new(
                ERR_MODEL_INVALID,
                format!("{name}: model has no input named {:?}", spec.input.name),
            ));
        }
        if !first.outputs().iter().any(|o| o.name() == spec.output.name) {
            return Err(Error::new(
                ERR_MODEL_INVALID,
                format!("{name}: model has no output named {:?}", spec.output.name),
            ));
        }
        drop(first);
        Ok(Model {
            spec,
            sessions,
            next: AtomicUsize::new(0),
        })
    }

    /// Runs the model on one prepared tensor. Returns the raw output values and
    /// the seconds spent waiting for a free session.
    pub fn run(&self, shape: Vec<usize>, data: Vec<f32>) -> Result<(Vec<f32>, f64)> {
        let fail = |e: ort::Error| Error::new(ERR_INFERENCE_FAILED, e);
        let input = Tensor::from_array((shape, data)).map_err(fail)?;
        let waited = Instant::now();
        // take any idle session; if all are busy, queue on the next one in turn
        let mut session = match self.sessions.iter().find_map(|s| s.try_lock().ok()) {
            Some(s) => s,
            None => {
                let i = self.next.fetch_add(1, Ordering::Relaxed) % self.sessions.len();
                // a panic inside ORT poisons the lock; the session itself stays usable
                self.sessions[i].lock().unwrap_or_else(|e| e.into_inner())
            }
        };
        let wait = waited.elapsed().as_secs_f64();
        let outputs = session
            .run(ort::inputs![self.spec.input.name.as_str() => input])
            .map_err(fail)?;
        let (_, values) = outputs[self.spec.output.name.as_str()]
            .try_extract_tensor::<f32>()
            .map_err(fail)?;
        Ok((values.to_vec(), wait))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_json() -> serde_json::Value {
        serde_json::json!({
            "spec": 1, "name": "m", "kind": "classifier",
            "input": {
                "name": "input", "layout": "NCHW",
                "resize": {"mode": "shorter_side", "size": 384, "filter": "bicubic"},
                "crop": {"width": 384, "height": 384},
                "channel_order": "RGB", "scale": 0.0039, "mean": [0.5, 0.5, 0.5], "std": [0.5, 0.5, 0.5]
            },
            "output": {"name": "logits", "activation": "softmax"},
            "labels": ["NSFW", "SFW"], "positive": ["NSFW"]
        })
    }

    fn parse(v: &serde_json::Value) -> Result<ModelSpec> {
        ModelSpec::parse(&v.to_string(), "m")
    }

    #[test]
    fn parses_valid_spec() {
        let s = parse(&spec_json()).unwrap();
        assert_eq!(s.input.layout, Layout::Nchw);
        assert_eq!(
            s.input.resize,
            ResizeSpec::ShorterSide {
                size: 384,
                filter: Filter::Bicubic
            }
        );
    }

    #[test]
    fn rejects_invalid_specs() {
        let cases: [(&str, serde_json::Value); 10] = [
            ("/spec", 2.into()),
            ("/name", "other".into()),
            ("/kind", "detector".into()),
            ("/input/channel_order", "RGBA".into()),
            ("/input/mean", serde_json::json!([0.5])),
            ("/input/std", serde_json::json!([0.5, 0.0, 0.5])),
            ("/input/crop/width", 385.into()),
            ("/positive", serde_json::json!(["porn"])),
            ("/labels", serde_json::json!(["NSFW", "NSFW"])),
            ("/sha256", "abc".into()),
        ];
        for (ptr, value) in cases {
            let mut v = spec_json();
            if v.pointer(ptr).is_none() {
                v[&ptr[1..]] = serde_json::Value::Null; // optional top-level key absent from the base spec
            }
            *v.pointer_mut(ptr).unwrap() = value;
            let err = parse(&v).unwrap_err();
            assert_eq!(err.code, ERR_MODEL_INVALID, "{ptr}");
            assert!(err.message.starts_with("ERR_MODEL_INVALID: "));
        }
        assert_eq!(
            ModelSpec::parse("{", "m").unwrap_err().code,
            ERR_MODEL_INVALID
        );
    }

    #[test]
    fn postprocess_softmax_and_positive_sum() {
        let s = parse(&spec_json()).unwrap();
        let (scores, nsfw) = s.postprocess(&[2.0, 0.0]).unwrap();
        assert!((scores[0].1 - 0.880797).abs() < 1e-5);
        assert!((scores[0].1 + scores[1].1 - 1.0).abs() < 1e-6);
        assert_eq!(nsfw, scores[0].1);
        assert_eq!(
            s.postprocess(&[1.0]).unwrap_err().code,
            ERR_INFERENCE_FAILED
        );
    }

    #[test]
    fn postprocess_without_activation_keeps_values() {
        let mut v = spec_json();
        v["output"]["activation"] = "none".into();
        v["labels"] = serde_json::json!(["a", "b", "c"]);
        v["positive"] = serde_json::json!(["a", "c"]);
        let s = parse(&v).unwrap();
        let (_, nsfw) = s.postprocess(&[0.25, 0.5, 0.25]).unwrap();
        assert_eq!(nsfw, 0.5);
    }
}
