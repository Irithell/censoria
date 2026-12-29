//! `censoria classify`: runtime and model selection, input reading, and the
//! decode, preprocess, run, combine sequence shared with the worker.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

use image::RgbImage;
use serde_json::{json, Map, Value};

use crate::config::{exe_dir, Combine, Opts};
use crate::errors::{
    Error, Result, ERR_INVALID_CONFIG, ERR_INVALID_INPUT, ERR_INVALID_REQUEST, ERR_RUNTIME_MISSING,
};
use crate::model::{self, CategoryScores, Model, NSFW};
use crate::{fail, preprocess, print_line};

/// Extensions looked for in directories; a file given by name is read whatever its extension.
const IMAGE_EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

#[cfg(target_os = "windows")]
const ORT_LIB_NAME: &str = "onnxruntime.dll";
#[cfg(target_os = "macos")]
const ORT_LIB_NAME: &str = "libonnxruntime.dylib";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const ORT_LIB_NAME: &str = "libonnxruntime.so";

/// Finds the ONNX Runtime library: --ort-lib / ORT_DYLIB_PATH, else next to the binary.
pub fn resolve_ort_lib(flag: &Option<PathBuf>) -> Result<PathBuf> {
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

pub fn init_runtime(flag: &Option<PathBuf>) -> Result<ort::environment::Environment> {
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

pub fn run(o: &Opts) -> i32 {
    if o.files.is_empty() {
        return fail(&Error::new(
            ERR_INVALID_REQUEST,
            "classify needs at least one file, directory, or -",
        ));
    }
    let files = match expand_targets(&o.files, o.recursive) {
        Ok(f) => f,
        Err(e) => return fail(&e),
    };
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
    for file in &files {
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

/// Replaces each directory by the images inside it, sorted; other paths pass through, so a
/// missing file becomes its own error line.
fn expand_targets(targets: &[String], recursive: bool) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for target in targets {
        if !Path::new(target).is_dir() {
            files.push(target.clone());
            continue;
        }
        let mut found = Vec::new();
        list_images(Path::new(target), recursive, &mut found)
            .map_err(|e| Error::new(ERR_INVALID_INPUT, format!("directory {target}: {e}")))?;
        found.sort();
        files.append(&mut found);
    }
    if files.is_empty() {
        return Err(Error::new(ERR_INVALID_INPUT, "no supported images found"));
    }
    Ok(files)
}

/// Collects the files of `dir` with a supported extension. Links to directories are not followed.
fn list_images(dir: &Path, recursive: bool, out: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if recursive {
                list_images(&path, recursive, out)?;
            }
        } else if path.extension().is_some_and(|e| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|known| e.eq_ignore_ascii_case(known))
        }) {
            out.push(path.display().to_string());
        }
    }
    Ok(())
}

/// Resolves the models of a request: the given names, or the only model in the directory.
pub fn model_names(dir: &Path, requested: &[String]) -> Result<Vec<String>> {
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
pub fn read_input(file: &str, max_bytes: u64) -> Result<Vec<u8>> {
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

pub fn too_big(what: &str, max_bytes: u64) -> Error {
    Error::new(
        ERR_INVALID_INPUT,
        format!("{what} is larger than --max-bytes ({max_bytes})"),
    )
}

/// Rejects empty inputs and inputs above `max_bytes` (0 = unlimited).
pub fn check_size(what: &str, bytes: &[u8], max_bytes: u64) -> Result<()> {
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
pub fn classify_image(
    models: &[&Model],
    combine: Combine,
    bytes: &[u8],
    start: Instant,
) -> Result<Value> {
    let img = preprocess::decode(bytes)?;
    let decode = ms(start.elapsed().as_secs_f64());
    let mut results = Vec::with_capacity(models.len());
    let mut by_category: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for model in models {
        let (result, categories) = run_model(model, &img)?;
        results.push(result);
        for (category, score) in categories {
            by_category.entry(category).or_default().push(score);
        }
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
    // each category combines only the models that declare it
    let join: fn(&[f32]) -> f32 = match combine {
        Combine::Mean => |s| s.iter().sum::<f32>() / s.len() as f32,
        Combine::Max => |s| s.iter().copied().fold(f32::MIN, f32::max),
        Combine::None => return Ok(v),
    };
    let scores = by_category.iter().map(|(c, s)| (c.clone(), join(s)));
    add_category_scores(&mut v, &scores.collect());
    Ok(v)
}

/// Adds `category_scores`, and `nsfw_score`: null when no model covers nudity, never a false 0.
fn add_category_scores(v: &mut Value, scores: &CategoryScores) {
    v["nsfw_score"] = json!(scores.get(NSFW).map(|s| round6(*s)));
    v["category_scores"] = scores
        .iter()
        .map(|(c, s)| (c.clone(), json!(round6(*s))))
        .collect();
}

/// Preprocesses and classifies a decoded image with one model.
fn run_model(model: &Model, img: &RgbImage) -> Result<(Value, CategoryScores)> {
    let t = Instant::now();
    let (shape, data) = preprocess::to_tensor(img, &model.spec.input);
    let t_pre = t.elapsed().as_secs_f64();

    let t = Instant::now();
    let (raw, wait) = model.run(shape, data)?;
    let (scores, categories) = model.spec.postprocess(&raw)?;
    let t_inf = t.elapsed().as_secs_f64() - wait;

    let scores: Map<String, Value> = scores
        .into_iter()
        .map(|(l, s)| (l, json!(round6(s))))
        .collect();
    let mut result = json!({
        "model": model.spec.name,
        "scores": scores,
        "timings_ms": { "preprocess": ms(t_pre), "wait": ms(wait), "inference": ms(t_inf) },
    });
    add_category_scores(&mut result, &categories);
    Ok((result, categories))
}
