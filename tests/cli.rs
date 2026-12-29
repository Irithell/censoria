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
    assert_eq!(
        v["data"]["version"],
        option_env!("CENSORIA_VERSION").unwrap_or("dev")
    );
    assert_eq!(v["data"]["update_mode"], "self");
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

/// Fixtures plus `inv`: the same network with the labels swapped, so its nsfw_score is 1 - NSFW.
fn two_models(name: &str) -> PathBuf {
    let dir = fixtures_copy(name);
    std::fs::create_dir_all(dir.join("inv")).unwrap();
    std::fs::copy(dir.join("tiny/model.onnx"), dir.join("inv/model.onnx")).unwrap();
    let mut spec: Value =
        serde_json::from_slice(&std::fs::read(dir.join("tiny/model.json")).unwrap()).unwrap();
    spec["name"] = json!("inv");
    spec["labels"] = json!(["sfw", "nsfw"]);
    std::fs::write(dir.join("inv/model.json"), spec.to_string()).unwrap();
    dir
}

#[test]
fn help_lists_commands_and_flags() {
    for args in [&["--help"][..], &["help"], &[]] {
        let out = censoria(args, Path::new(FIXTURES), None);
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout);
        for want in [
            "USAGE:",
            "COMMANDS:",
            "classify",
            "worker",
            "--combine",
            "--pretty",
            "EXAMPLES:",
        ] {
            assert!(text.contains(want), "{args:?} help misses {want}");
        }
    }
}

#[test]
fn command_help_lists_only_its_flags() {
    let out = censoria(&["update", "-h"], Path::new(FIXTURES), None);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("--check") && text.contains("--pretty"),
        "{text}"
    );
    assert!(!text.contains("--model"), "{text}");
    let out = censoria(&["frob", "-h"], Path::new(FIXTURES), None);
    assert_eq!(lines(&out)[0]["error"]["code"], "ERR_INVALID_REQUEST");
}

/// Every flag in the help must be accepted by the parser.
#[test]
fn documented_flags_are_accepted() {
    let help = censoria(&["help"], Path::new(FIXTURES), None);
    let text = String::from_utf8_lossy(&help.stdout).into_owned();
    let flags = text.split("ENVIRONMENT").next().unwrap().lines();
    let flags: Vec<&str> = flags.filter_map(|l| l.strip_prefix("    --")).collect();
    assert_eq!(flags.len(), 13, "{flags:?}");
    for line in flags {
        let mut words = line.split_whitespace();
        let flag = format!("--{}", words.next().unwrap());
        let value = match words.next() {
            Some("<mode>") => Some("max"),
            Some(w) if w.starts_with('<') => Some("1"),
            _ => None,
        };
        let mut args = vec!["version", &flag];
        args.extend(value);
        let out = censoria(&args, Path::new(FIXTURES), None);
        assert!(out.status.success(), "{args:?}");
    }
}

#[test]
fn flags_go_before_the_command_too() {
    let out = censoria(&["--pretty", "models"], Path::new(FIXTURES), None);
    assert!(String::from_utf8_lossy(&out.stdout).contains("\n  \"data\""));
    for args in [&["--pretty", "-v"][..], &["--version"]] {
        let out = censoria(args, Path::new(FIXTURES), None);
        assert!(out.status.success(), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("update_mode"));
    }
    let out = censoria(&["--pretty"], Path::new(FIXTURES), None);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn completions_print_a_script_per_shell() {
    for shell in ["bash", "zsh", "fish"] {
        let out = censoria(&["completions", shell], Path::new(FIXTURES), None);
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("classify worker models doctor"), "{text}");
        assert!(!text.contains("@COMMANDS@"));
    }
    let out = censoria(&["completions", "tcsh"], Path::new(FIXTURES), None);
    assert_eq!(lines(&out)[0]["error"]["code"], "ERR_INVALID_REQUEST");
}

#[test]
fn update_rejects_arguments_before_any_request() {
    let v = update(&["now"], "http://127.0.0.1:1");
    assert_eq!(v["error"]["code"], "ERR_INVALID_REQUEST");
}

#[test]
fn doctor_loads_every_model() {
    let Some(lib) = runtime() else { return };
    let dir = two_models("doctor");
    let ok = censoria(&["doctor", "--ort-lib", &lib], &dir, None);
    std::fs::write(dir.join("inv/model.onnx"), "broken").unwrap();
    let broken = censoria(&["doctor", "--ort-lib", &lib], &dir, None);
    std::fs::write(dir.join("inv/model.json"), "{}").unwrap();
    let bad_spec = censoria(&["doctor", "--ort-lib", &lib], &dir, None);
    let no_runtime = censoria(&["doctor", "--ort-lib", "missing.so"], &dir, None);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(ok.status.success());
    let data = &lines(&ok)[0]["data"];
    assert_eq!(data["runtime_path"], json!(lib));
    assert_eq!(data["models"][1]["name"], "tiny");
    let e = &lines(&broken)[0]["error"];
    assert_eq!(e["code"], "ERR_MODEL_INVALID");
    assert!(e["message"].as_str().unwrap().contains("1 of 2"), "{e}");
    assert_eq!(broken.status.code(), Some(1));
    let e = &lines(&bad_spec)[0]["error"]["message"];
    assert!(e.as_str().unwrap().contains("model.json of inv"), "{e}");
    assert_eq!(
        lines(&no_runtime)[0]["error"]["code"],
        "ERR_RUNTIME_MISSING"
    );
}

#[test]
fn classify_expands_directories() {
    let Some(lib) = runtime() else { return };
    let dir = fixtures_copy("dirs");
    let inbox = dir.join("inbox");
    std::fs::create_dir_all(inbox.join("sub")).unwrap();
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    for f in ["b.PNG", "a.png", "sub/c.png"] {
        std::fs::copy(image(), inbox.join(f)).unwrap();
    }
    std::fs::write(inbox.join("notes.txt"), "not an image").unwrap();
    let path = |p: &Path| p.display().to_string();
    let run = |args: &[&str]| {
        let mut all = vec!["classify", "--ort-lib", &lib];
        all.extend_from_slice(args);
        let out = censoria(&all, &dir, None);
        (out.status.code(), lines(&out))
    };
    let (_, flat) = run(&[&path(&inbox)]);
    let (_, deep) = run(&["--recursive", &path(&inbox), &image()]);
    let (code, empty) = run(&[&path(&dir.join("empty"))]);
    std::fs::remove_dir_all(&dir).unwrap();

    let files = |l: &[Value]| -> Vec<String> {
        l.iter()
            .map(|v| {
                assert_eq!(v["ok"], true, "{v}");
                v["file"].as_str().unwrap().to_string()
            })
            .collect()
    };
    let (a, b) = (path(&inbox.join("a.png")), path(&inbox.join("b.PNG")));
    let c = path(&inbox.join("sub").join("c.png"));
    assert_eq!(files(&flat), [a.clone(), b.clone()]);
    assert_eq!(files(&deep), [a, b, c, image()]);
    assert_eq!(code, Some(1));
    assert_eq!(empty[0]["error"]["code"], "ERR_INVALID_INPUT");
}

#[test]
fn pretty_prints_indented_json() {
    let out = censoria(&["models", "--pretty"], Path::new(FIXTURES), None);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\n  \"data\""), "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["data"]["models"][0]["name"], "tiny");
}

#[test]
fn several_models_combine_scores() {
    let Some(lib) = runtime() else { return };
    let dir = two_models("combine");
    let run = |extra: &[&str]| {
        let mut args = vec!["classify", "--ort-lib", &lib];
        args.extend_from_slice(extra);
        let img = image();
        args.push(&img);
        lines(&censoria(&args, &dir, None)).remove(0)
    };
    let mean = run(&["--model", "tiny,inv"]);
    let max = run(&["--model", "tiny", "--model", "inv", "--combine", "max"]);
    let none = run(&["--model", "inv,tiny", "--combine", "none"]);
    let dup = run(&["--model", "tiny,tiny"]);
    std::fs::remove_dir_all(&dir).unwrap();

    let d = &mean["data"];
    assert_eq!(d["models"], json!(["tiny", "inv"]));
    assert_eq!(d["combine"], "mean");
    assert_eq!(d["nsfw_score"].as_f64().unwrap(), 0.5);
    assert_eq!(d["image"], json!({"width": 16, "height": 16}));
    assert_eq!(d["results"][0]["nsfw_score"].as_f64().unwrap(), NSFW);
    assert_eq!(d["results"][1]["nsfw_score"].as_f64().unwrap(), 0.377541);
    assert!(d["timings_ms"]["decode"].is_number());
    assert!(d["results"][1]["timings_ms"]["inference"].is_number());

    assert_eq!(max["data"]["nsfw_score"].as_f64().unwrap(), NSFW);
    assert_eq!(none["data"]["combine"], "none");
    assert!(none["data"].get("nsfw_score").is_none());
    assert_eq!(none["data"]["results"][0]["model"], "inv");
    assert_eq!(dup["error"]["code"], "ERR_INVALID_REQUEST");
}

/// `two_models` plus `gore`: the same network as a spec 2 model that only covers gore.
fn with_gore(name: &str) -> PathBuf {
    let dir = two_models(name);
    std::fs::create_dir_all(dir.join("gore")).unwrap();
    std::fs::copy(dir.join("tiny/model.onnx"), dir.join("gore/model.onnx")).unwrap();
    let mut spec: Value =
        serde_json::from_slice(&std::fs::read(dir.join("tiny/model.json")).unwrap()).unwrap();
    spec["spec"] = json!(2);
    spec["name"] = json!("gore");
    spec["labels"] = json!(["gore", "safe"]);
    spec.as_object_mut().unwrap().remove("positive");
    spec["categories"] = json!({"gore": ["gore"]});
    std::fs::write(dir.join("gore/model.json"), spec.to_string()).unwrap();
    dir
}

#[test]
fn categories_combine_only_the_models_that_declare_them() {
    let listed = with_gore("categories-list");
    let models = lines(&censoria(&["models"], &listed, None)).remove(0)["data"]["models"].take();
    std::fs::remove_dir_all(&listed).unwrap();
    assert_eq!(models[0]["categories"], json!({"gore": ["gore"]}));
    assert_eq!(models[0]["positive"], Value::Null);
    assert_eq!(models[2]["categories"], json!({"nsfw": ["nsfw"]}));
    assert_eq!(models[2]["positive"], json!(["nsfw"]));

    let Some(lib) = runtime() else { return };
    let dir = with_gore("categories");
    let run = |names: &str, combine: &str| {
        let img = image();
        let args = [
            "classify",
            "--ort-lib",
            &lib,
            "--model",
            names,
            "--combine",
            combine,
            &img,
        ];
        lines(&censoria(&args, &dir, None)).remove(0)["data"].take()
    };
    let mixed = run("tiny,inv,gore", "mean");
    let max = run("tiny,inv,gore", "max");
    let none = run("tiny,gore", "none");
    let gore = run("gore", "mean");
    let tiny = run("tiny", "mean");
    std::fs::remove_dir_all(&dir).unwrap();

    // the gore score must not move the nsfw mean
    assert_eq!(mixed["nsfw_score"], 0.5);
    assert_eq!(mixed["category_scores"], json!({"gore": NSFW, "nsfw": 0.5}));
    assert_eq!(mixed["results"][2]["nsfw_score"], Value::Null);
    assert_eq!(max["category_scores"], json!({"gore": NSFW, "nsfw": NSFW}));
    assert!(none.get("category_scores").is_none() && none.get("nsfw_score").is_none());
    assert_eq!(none["results"][1]["category_scores"], json!({"gore": NSFW}));
    // no model covers nudity: present and null, not 0
    assert_eq!(gore.get("nsfw_score"), Some(&Value::Null));
    assert_eq!(gore["category_scores"], json!({"gore": NSFW}));
    assert_eq!(tiny["nsfw_score"], NSFW);
    assert_eq!(tiny["category_scores"], json!({"nsfw": NSFW}));
}

#[test]
fn worker_runs_several_models() {
    let Some(lib) = runtime() else { return };
    let dir = two_models("worker");
    let requests = [
        json!({"id": "mean", "op": "classify", "models": ["tiny", "inv"], "combine": "mean", "file_path": image()}),
        json!({"id": "max", "op": "classify", "models": ["tiny", "inv"], "combine": "max", "file_path": image()}),
        json!({"id": "default", "op": "classify", "file_path": image()}),
        json!({"id": "both", "op": "classify", "model": "tiny", "models": ["inv"], "file_path": image()}),
        json!({"id": "empty", "op": "classify", "models": [], "file_path": image()}),
        json!({"id": "combine", "op": "classify", "models": ["tiny", "inv"], "combine": "avg", "file_path": image()}),
    ];
    let stdin: String = requests.iter().map(|r| format!("{r}\n")).collect();
    // --model sets the worker's default: both models, combined with max
    let out = censoria(
        &[
            "worker",
            "--ort-lib",
            &lib,
            "--model",
            "tiny,inv",
            "--combine",
            "max",
        ],
        &dir,
        Some(stdin.as_bytes()),
    );
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(out.status.success());
    let l = lines(&out);
    let by_id = |id: &str| l.iter().find(|v| v["id"] == id).unwrap().clone();
    assert_eq!(by_id("mean")["data"]["nsfw_score"].as_f64().unwrap(), 0.5);
    assert_eq!(by_id("max")["data"]["nsfw_score"].as_f64().unwrap(), NSFW);
    assert_eq!(by_id("default")["data"]["combine"], "max");
    assert_eq!(
        by_id("default")["data"]["nsfw_score"].as_f64().unwrap(),
        NSFW
    );
    for id in ["both", "empty", "combine"] {
        assert_eq!(by_id(id)["error"]["code"], "ERR_INVALID_REQUEST", "{id}");
    }
}

#[test]
fn banner_dot_sits_over_the_i() {
    let out = censoria(&["--help"], Path::new(FIXTURES), None);
    let text = String::from_utf8_lossy(&out.stdout);
    let rows: Vec<&str> = text.lines().skip(1).take(5).collect();
    let dot = rows[0].find('_').unwrap();
    assert_eq!(rows[1].find("(_)").map(|i| i + 1), Some(dot), "{text}");
    // the stem of the i continues straight down
    for row in &rows[2..] {
        assert_eq!(
            &row[dot - 1..=dot + 1],
            if row == &rows[4] { "|_|" } else { "| |" }
        );
    }
}

/// Serves canned HTTP responses: path -> (status, extra headers, body). Answers `n` requests.
fn http_server(routes: Vec<(&'static str, u16, &'static str, Vec<u8>)>, n: usize) -> String {
    use std::io::{BufRead, BufReader};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(n) {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() <= 2 {
                    break;
                }
            }
            let path = request.split_whitespace().nth(1).unwrap_or("");
            let (status, headers, body) = routes
                .iter()
                .find(|r| r.0 == path)
                .map(|r| (r.1, r.2, r.3.clone()))
                .unwrap_or((404, "", Vec::new()));
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
                body.len()
            );
            let _ = stream.write_all(&body);
        }
    });
    format!("http://{addr}")
}

fn update(args: &[&str], api: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_censoria"));
    child
        .arg("update")
        .args(args)
        .env("CENSORIA_UPDATE_API", api)
        .env("CENSORIA_UPDATE_DOWNLOAD", format!("{api}/download"))
        .env_remove("GITHUB_TOKEN")
        .env_remove("HTTPS_PROXY")
        .env_remove("https_proxy")
        .env_remove("HTTP_PROXY")
        .env_remove("http_proxy")
        .env_remove("ALL_PROXY");
    let out = child.output().unwrap();
    lines(&out).remove(0)
}

#[test]
fn update_check_reports_the_latest_release() {
    let api = http_server(
        vec![(
            "/releases/latest",
            200,
            "",
            json!({"tag_name": "v9.9.9"}).to_string().into_bytes(),
        )],
        2,
    );
    let v = update(&["--check"], &api);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["data"]["latest_version"], "v9.9.9");
    // test builds are "dev" builds, which update never replaces
    assert_eq!(v["data"]["version"], "dev");
    assert_eq!(v["data"]["update_available"], false);
    assert_eq!(v["data"]["reason"], "dev_build");

    let v = update(&[], &api);
    assert_eq!(v["data"]["updated"], false, "{v}");
    assert_eq!(v["data"]["reason"], "dev_build");
}

#[test]
fn update_explains_api_failures() {
    let reset = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 600;
    let limited: &'static str = Box::leak(
        format!("X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: {reset}\r\n").into_boxed_str(),
    );
    let api = http_server(vec![("/releases/latest", 403, limited, "{}".into())], 1);
    let v = update(&["--check"], &api);
    assert_eq!(v["error"]["code"], "ERR_NETWORK");
    let msg = v["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("rate limit") && msg.contains("10 min"),
        "{msg}"
    );

    let api = http_server(vec![], 1);
    let v = update(&["--check"], &api);
    assert_eq!(v["error"]["code"], "ERR_NETWORK");
    assert!(v["error"]["message"].as_str().unwrap().contains("404"));
}

fn sha256(data: &[u8]) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for (path, body) in files {
        let mut header = tar::Header::new_gnu();
        // written directly, because the tar crate refuses to create `..` paths
        header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
        header.set_size(body.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append(&header, *body).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

/// A `models` release: tiny v1 and v2, tiny v3 with a future spec, and packages that must fail.
/// Returns the download URL and a models directory that does not exist yet.
fn model_release(name: &str) -> (String, PathBuf) {
    let onnx = std::fs::read(format!("{FIXTURES}/tiny/model.onnx")).unwrap();
    let spec = |name: &str, spec: u32, source: &str| -> Value {
        let text = std::fs::read(format!("{FIXTURES}/tiny/model.json")).unwrap();
        let mut v: Value = serde_json::from_slice(&text).unwrap();
        v["name"] = json!(name);
        v["spec"] = json!(spec);
        v["source"] = json!(source);
        v
    };
    let mut routes: Vec<(&'static str, u16, &'static str, Vec<u8>)> = Vec::new();
    let mut entries = Vec::new();
    let mut publish = |name: &str, version: u32, model: Value, extra: &[(&str, &[u8])]| {
        // the published file may be formatted differently from the manifest
        let text = serde_json::to_vec_pretty(&model).unwrap();
        let (json_path, onnx_path) = (format!("{name}/model.json"), format!("{name}/model.onnx"));
        let mut files: Vec<(&str, &[u8])> = vec![(&json_path, &text)];
        if name != "partial" {
            files.push((&onnx_path, &onnx));
        }
        files.extend_from_slice(extra);
        let package = tar_gz(&files);
        let hash = match name {
            "corrupt" => "0".repeat(64),
            _ => sha256(&package),
        };
        entries.push(json!({
            "name": name, "version": version, "license": "MIT", "size": package.len(),
            "sha256": hash, "model": model,
        }));
        let path = format!("/download/models/{name}-v{version}.tar.gz");
        let headers = match name {
            "cut" => "Content-Length: 99999999\r\n",
            _ => "",
        };
        routes.push((Box::leak(path.into_boxed_str()), 200, headers, package));
    };
    publish("tiny", 1, spec("tiny", 1, "first"), &[]);
    publish("tiny", 2, spec("tiny", 1, "second"), &[]);
    publish("tiny", 3, spec("tiny", 3, "future"), &[]);
    publish("future", 1, spec("future", 3, "future"), &[]);
    publish("corrupt", 1, spec("corrupt", 1, ""), &[]);
    publish("cut", 1, spec("cut", 1, ""), &[]);
    publish("partial", 1, spec("partial", 1, ""), &[]);
    publish("evil", 1, spec("evil", 1, ""), &[("../../escaped", b"x")]);
    publish("..", 1, spec("..", 1, ""), &[]);
    let manifest = json!({ "manifest": 1, "models": entries }).to_string();
    routes.push(("/download/models/manifest.json", 200, "", manifest.into()));
    let base = std::env::temp_dir().join(format!("censoria-pkg-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    (http_server(routes, usize::MAX), base.join("models"))
}

fn models_cmd(url: &str, dir: &Path, args: &[&str]) -> (Option<i32>, Vec<Value>) {
    let out = Command::new(env!("CARGO_BIN_EXE_censoria"))
        .arg("models")
        .args(args)
        .env("CENSORIA_MODELS_DIR", dir)
        .env("CENSORIA_UPDATE_DOWNLOAD", format!("{url}/download"))
        .env("NO_PROXY", "*")
        .output()
        .unwrap();
    (out.status.code(), lines(&out))
}

#[test]
fn models_install_and_update() {
    let (url, dir) = model_release("install");
    let run = |args: &[&str]| models_cmd(&url, &dir, args);
    let source = || -> Value {
        let text = std::fs::read(dir.join("tiny/model.json")).unwrap();
        serde_json::from_slice::<Value>(&text).unwrap()["source"].take()
    };

    // the newest version this binary can run, not the newest published
    let (code, l) = run(&["install", "tiny"]);
    assert_eq!(code, Some(0), "{l:?}");
    assert_eq!(l[0]["model"], "tiny");
    assert_eq!(l[0]["data"]["installed"], true);
    assert_eq!(l[0]["data"]["version"], 2);
    assert_eq!(source(), "second");
    let listed = lines(&censoria(&["models"], &dir, None)).remove(0);
    assert_eq!(listed["data"]["models"][0]["valid"], true, "{listed}");
    let again = &run(&["install", "tiny"]).1[0]["data"];
    assert_eq!(again["installed"], false);
    assert_eq!(again["reason"], "up_to_date");

    // an older package is updated, and files the user added stay
    let mut old: Value =
        serde_json::from_slice(&std::fs::read(dir.join("tiny/model.json")).unwrap()).unwrap();
    old["source"] = json!("first");
    std::fs::write(dir.join("tiny/model.json"), old.to_string()).unwrap();
    std::fs::write(dir.join("tiny/notes.txt"), "mine").unwrap();
    let (code, l) = run(&["install", "tiny"]);
    assert_eq!(code, Some(1));
    assert_eq!(l[0]["error"]["code"], "ERR_MODEL_EXISTS");
    let check = &run(&["update", "--check"]).1[0]["data"];
    assert_eq!(check["update_available"], true, "{check}");
    assert_eq!(check["version"], 1);
    assert_eq!(source(), "first", "--check changes nothing");
    let done = &run(&["update"]).1[0]["data"];
    assert_eq!(done["updated"], true, "{done}");
    assert_eq!(done["previous_version"], 1);
    assert_eq!(done["new_version"], 2);
    assert_eq!(source(), "second");
    assert_eq!(
        std::fs::read_to_string(dir.join("tiny/notes.txt")).unwrap(),
        "mine"
    );

    // an edited model is only replaced with --force
    old["source"] = json!("edited");
    std::fs::write(dir.join("tiny/model.json"), old.to_string()).unwrap();
    let kept = &run(&["update", "tiny"]).1[0]["data"];
    assert_eq!(kept["updated"], false);
    assert_eq!(kept["reason"], "modified");
    let refused = &run(&["install", "tiny"]).1[0]["error"];
    assert_eq!(refused["code"], "ERR_MODEL_EXISTS");
    assert_eq!(source(), "edited");
    assert_eq!(run(&["update", "--force"]).1[0]["data"]["updated"], true);
    assert_eq!(source(), "second");

    // a missing model.onnx is repaired; a model of the user's own is left alone
    std::fs::remove_file(dir.join("tiny/model.onnx")).unwrap();
    std::fs::create_dir_all(dir.join("mine")).unwrap();
    std::fs::write(dir.join("mine/model.json"), "{}").unwrap();
    let (code, l) = run(&["update"]);
    assert_eq!(code, Some(0), "{l:?}");
    assert_eq!(l[0]["model"], "mine");
    assert_eq!(l[0]["data"]["reason"], "not_published");
    assert_eq!(l[1]["data"]["updated"], true);
    assert!(dir.join("tiny/model.onnx").is_file());

    let available = run(&["available"]).1.remove(0)["data"]["models"].take();
    let find = |n: &str| {
        let list = available.as_array().unwrap();
        list.iter().find(|m| m["name"] == n).unwrap().clone()
    };
    assert_eq!(find("tiny")["version"], 2);
    assert_eq!(find("tiny")["installed_version"], 2);
    assert_eq!(find("tiny")["categories"], json!({"nsfw": ["nsfw"]}));
    assert_eq!(find("future")["supported"], false);
    assert_eq!(find("cut")["installed"], false);
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

#[test]
fn models_install_failures_change_nothing() {
    let (url, dir) = model_release("failures");
    let run = |args: &[&str]| models_cmd(&url, &dir, args);
    for (name, want) in [
        ("corrupt", "ERR_UPDATE_FAILED"),
        ("partial", "ERR_UPDATE_FAILED"),
        ("cut", "ERR_NETWORK"),
        ("unknown", "ERR_INVALID_REQUEST"),
        ("future", "ERR_INVALID_REQUEST"),
        ("..", "ERR_INVALID_REQUEST"),
        ("../x", "ERR_INVALID_REQUEST"),
    ] {
        let (code, l) = run(&["install", name]);
        assert_eq!(code, Some(1), "{name}");
        assert_eq!(l[0]["error"]["code"], want, "{name}: {}", l[0]);
        let left = std::fs::read_dir(&dir).map_or(0, |d| d.count());
        assert_eq!(left, 0, "{name} left files behind");
    }
    // `..` entries of an archive are dropped
    let (_, l) = run(&["install", "evil"]);
    assert_eq!(l[0]["ok"], true, "{}", l[0]);
    let base = dir.parent().unwrap();
    assert!(!base.join("escaped").exists() && !dir.join("escaped").exists());

    // one failure does not stop the others
    let (code, l) = run(&["install", "corrupt", "tiny"]);
    assert_eq!(code, Some(1));
    assert_eq!((&l[0]["ok"], &l[1]["ok"]), (&json!(false), &json!(true)));

    for args in [
        &["frob"][..],
        &["install"],
        &["available", "x"],
        &["update", "cut"],
    ] {
        let (code, l) = run(args);
        assert_eq!(code, Some(1), "{args:?}");
        assert_eq!(l[0]["error"]["code"], "ERR_INVALID_REQUEST", "{args:?}");
    }
    let (_, l) = models_cmd("http://127.0.0.1:1", &dir, &["available"]);
    assert_eq!(l[0]["error"]["code"], "ERR_NETWORK");
    std::fs::remove_dir_all(base).unwrap();
}

/// A worker with stdin kept open, answered `ping` (so its signal handler is installed).
#[cfg(unix)]
struct Worker {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    out: std::io::BufReader<std::process::ChildStdout>,
    dir: PathBuf,
}

#[cfg(unix)]
impl Worker {
    fn start(name: &str, args: &[&str]) -> Option<Worker> {
        let lib = runtime()?;
        let dir = fixtures_copy(name);
        let mut child = Command::new(env!("CARGO_BIN_EXE_censoria"))
            .arg("worker")
            .args(["--ort-lib", &lib, "--models-dir"])
            .arg(&dir)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut w = Worker {
            child,
            stdin,
            out,
            dir,
        };
        w.send(&json!({"id": "ready", "op": "ping"}));
        assert_eq!(w.read()["id"], "ready");
        Some(w)
    }

    fn send(&mut self, v: &Value) {
        writeln!(self.stdin, "{v}").unwrap();
    }

    /// Sends a classify whose `file_path` is a FIFO, and returns once the worker is reading
    /// it: the request runs until the returned writer gets the image (`release`) or the
    /// process exits.
    fn running(&mut self, id: &str) -> std::fs::File {
        let fifo = self.dir.join(format!("{id}.fifo"));
        assert!(Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        self.send(&json!({"id": id, "op": "classify", "file_path": fifo}));
        // opening the write end blocks until the worker opens the read end
        std::fs::OpenOptions::new().write(true).open(&fifo).unwrap()
    }

    fn read(&mut self) -> Value {
        use std::io::BufRead;
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or(Value::Null)
    }

    fn signal(&self) {
        let pid = self.child.id().to_string();
        assert!(Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success());
        // let the handler set the stopping flag before the test goes on
        std::thread::sleep(std::time::Duration::from_millis(100));
    }

    /// Waits for the exit; returns the exit code and the responses written after `ready`.
    fn finish(mut self) -> (i32, Vec<Value>) {
        use std::io::Read;
        let status = self.child.wait().unwrap();
        let mut rest = String::new();
        self.out.read_to_string(&mut rest).unwrap();
        std::fs::remove_dir_all(&self.dir).unwrap();
        let rest = rest
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        (status.code().unwrap_or(-1), rest)
    }
}

#[cfg(unix)]
fn release(mut fifo: std::fs::File) {
    fifo.write_all(&std::fs::read(image()).unwrap()).unwrap();
}

#[cfg(unix)]
fn code_of(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or("ok")
}

#[cfg(unix)]
#[test]
fn sigterm_answers_queued_requests_and_lets_running_ones_finish() {
    let Some(mut w) = Worker::start(
        "sig-queue",
        &["--concurrency", "1", "--shutdown-timeout-ms", "0"],
    ) else {
        return;
    };
    let running = w.running("running");
    for i in 0..3 {
        w.send(&json!({"id": format!("queued{i}"), "op": "ping"}));
    }
    w.signal();
    w.send(&json!({"id": "late", "op": "ping"}));
    std::thread::sleep(std::time::Duration::from_millis(100));
    release(running);
    let (code, got) = w.finish();
    let ids: Vec<_> = got.iter().map(|v| v["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["running", "queued0", "queued1", "queued2", "late"]);
    assert_eq!(code_of(&got[0]), "ok", "{}", got[0]);
    for v in &got[1..] {
        assert_eq!(code_of(v), "ERR_SHUTTING_DOWN", "{v}");
    }
    assert_eq!(code, 1);
}

#[cfg(unix)]
#[test]
fn sigterm_after_requests_finished_exits_zero() {
    let Some(mut w) = Worker::start("sig-done", &["--shutdown-timeout-ms", "0"]) else {
        return;
    };
    let running = w.running("running");
    w.signal();
    release(running);
    let (code, got) = w.finish();
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(code_of(&got[0]), "ok", "{}", got[0]);
    assert_eq!(code, 0);
}

#[cfg(unix)]
#[test]
fn sigterm_timeout_refuses_the_running_request() {
    let Some(mut w) = Worker::start("sig-timeout", &["--shutdown-timeout-ms", "50"]) else {
        return;
    };
    let _running = w.running("running");
    w.signal();
    let (code, got) = w.finish();
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0]["id"], "running");
    assert_eq!(code_of(&got[0]), "ERR_SHUTTING_DOWN");
    assert_eq!(code, 1);
}

#[cfg(unix)]
#[test]
fn sigterm_on_an_idle_worker_exits_zero() {
    let Some(w) = Worker::start("sig-idle", &[]) else {
        return;
    };
    w.signal();
    let (code, got) = w.finish();
    assert!(got.is_empty(), "{got:?}");
    assert_eq!(code, 0);
}

#[cfg(unix)]
#[test]
fn second_sigterm_stops_waiting() {
    let Some(mut w) = Worker::start("sig-twice", &["--shutdown-timeout-ms", "0"]) else {
        return;
    };
    let _running = w.running("running");
    w.signal();
    w.signal();
    let (code, got) = w.finish();
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(code_of(&got[0]), "ERR_SHUTTING_DOWN");
    assert_eq!(code, 1);
}
