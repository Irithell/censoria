//! End-to-end tests of the binary with a tiny synthetic model (tests/fixtures/tiny).
//!
//! Tests that run a model need the ONNX Runtime library in `ORT_DYLIB_PATH`; without it they
//! are skipped with a message, so `cargo test` still works on a machine without the runtime.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use base64::Engine;
use serde_json::{json, Value};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
/// softmax(0.75, 0.25): the image is 3/4 red and 1/4 blue, and the model outputs [mean R, mean B].
const NSFW: f64 = 0.622459;

fn runtime() -> Option<String> {
    let lib = std::env::var("ORT_DYLIB_PATH")
        .ok()
        .filter(|p| !p.is_empty());
    if lib.is_none() {
        assert!(
            std::env::var_os("CI").is_none(),
            "ORT_DYLIB_PATH must be set in CI"
        );
        eprintln!("skipped: set ORT_DYLIB_PATH to the ONNX Runtime library to run this test");
    }
    lib
}

fn censoria(args: &[&str], models_dir: &Path, stdin: Option<&[u8]>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_censoria"))
        .args(args)
        .env("CENSORIA_MODELS_DIR", models_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn censoria");
    let mut input = child.stdin.take().unwrap();
    input.write_all(stdin.unwrap_or_default()).unwrap();
    drop(input);
    child.wait_with_output().expect("wait for censoria")
}

fn lines(out: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect()
}

fn image() -> String {
    format!("{FIXTURES}/image.png")
}

/// A copy of the fixtures in a fresh directory, for tests that change them.
fn fixtures_copy(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("censoria-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("tiny")).unwrap();
    for f in ["model.onnx", "model.json"] {
        std::fs::copy(format!("{FIXTURES}/tiny/{f}"), dir.join("tiny").join(f)).unwrap();
    }
    dir
}

#[test]
fn version_needs_no_runtime() {
    let out = censoria(&["version"], Path::new(FIXTURES), None);
    assert!(out.status.success());
    let v = &lines(&out)[0];
    assert_eq!(v["ok"], true);
    assert_eq!(v["data"]["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn models_lists_the_fixture() {
    let out = censoria(&["models"], Path::new(FIXTURES), None);
    assert!(out.status.success());
    let models = &lines(&out)[0]["data"]["models"];
    assert_eq!(models.as_array().unwrap().len(), 1);
    assert_eq!(models[0]["name"], "tiny");
    assert_eq!(models[0]["valid"], true);
    assert_eq!(models[0]["onnx_present"], true);
}

#[test]
fn classify_file_stdin_and_missing_file() {
    let Some(lib) = runtime() else { return };
    let png = std::fs::read(image()).unwrap();
    let out = censoria(
        &["classify", "--ort-lib", &lib, &image(), "-", "missing.png"],
        Path::new(FIXTURES),
        Some(&png),
    );
    assert_eq!(
        out.status.code(),
        Some(1),
        "a failed file makes the exit code 1"
    );
    let l = lines(&out);
    assert_eq!(l.len(), 3);
    for (v, file) in l[..2].iter().zip([image().as_str(), "-"]) {
        assert_eq!(v["file"], file);
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["data"]["model"], "tiny");
        assert_eq!(v["data"]["nsfw_score"].as_f64().unwrap(), NSFW);
        assert_eq!(v["data"]["scores"]["sfw"].as_f64().unwrap(), 0.377541);
        assert_eq!(v["data"]["image"], json!({"width": 16, "height": 16}));
    }
    assert_eq!(l[2]["ok"], false);
    assert_eq!(l[2]["error"]["code"], "ERR_INVALID_INPUT");
}

#[test]
fn sha256_mismatch_is_rejected() {
    let Some(lib) = runtime() else { return };
    let dir = fixtures_copy("sha");
    let spec_path = dir.join("tiny/model.json");
    let mut spec: Value = serde_json::from_slice(&std::fs::read(&spec_path).unwrap()).unwrap();
    spec["sha256"] = json!("0".repeat(64));
    std::fs::write(&spec_path, spec.to_string()).unwrap();

    let out = censoria(&["classify", "--ort-lib", &lib, &image()], &dir, None);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v = &lines(&out)[0];
    assert_eq!(v["error"]["code"], "ERR_MODEL_INVALID");
    assert!(v["error"]["message"].as_str().unwrap().contains("sha256"));
}

#[test]
fn worker_answers_every_request_by_id() {
    let Some(lib) = runtime() else { return };
    let b64 = base64::engine::general_purpose::STANDARD.encode(std::fs::read(image()).unwrap());
    let requests = [
        json!({"id": "ping", "op": "ping"}),
        json!({"id": "file", "op": "classify", "file_path": image()}),
        json!({"id": "b64", "op": "classify", "model": "tiny", "image_base64": b64}),
        json!({"id": "bad", "op": "frob"}),
    ];
    let stdin: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let out = censoria(
        &["worker", "--ort-lib", &lib, "--concurrency", "2"],
        Path::new(FIXTURES),
        Some(stdin.as_bytes()),
    );
    assert!(out.status.success());
    let by_id = |id: &str| -> Value {
        let l = lines(&out);
        let matching: Vec<_> = l.into_iter().filter(|v| v["id"] == id).collect();
        assert_eq!(matching.len(), 1, "exactly one response for {id}");
        matching.into_iter().next().unwrap()
    };
    assert_eq!(by_id("ping")["data"], json!({"pong": true}));
    for id in ["file", "b64"] {
        assert_eq!(by_id(id)["data"]["nsfw_score"].as_f64().unwrap(), NSFW);
    }
    assert_eq!(by_id("bad")["error"]["code"], "ERR_INVALID_REQUEST");
}
