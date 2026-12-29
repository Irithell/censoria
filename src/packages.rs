//! `censoria models available|install|update`: model packages from the `models` release.
//!
//! `manifest.json` in that release lists every package with the content of its `model.json`,
//! so an installed model is recognized by comparing files, with no local record to keep.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::config::Opts;
use crate::errors::{
    Error, Result, ERR_INVALID_REQUEST, ERR_MODEL_EXISTS, ERR_NETWORK, ERR_UPDATE_FAILED,
};
use crate::model::{hex, list_dirs, ModelSpec, MODEL_FILE, SPEC_FILE};
use crate::update::{self, Endpoints};
use crate::{fail, print_line};

const MAX_MANIFEST_BYTES: u64 = 4 << 20;

#[derive(Deserialize)]
struct Manifest {
    /// Format version of manifest.json; only 1 exists.
    manifest: u32,
    models: Vec<Package>,
}

/// One published version of a model, in `<name>-v<version>.tar.gz`.
#[derive(Deserialize)]
struct Package {
    name: String,
    version: u64,
    license: String,
    /// Size and SHA-256 of the package.
    size: u64,
    sha256: String,
    /// The model.json inside the package.
    model: Value,
}

impl Package {
    /// Whether this binary can run the model. The name becomes a directory, so it is checked too.
    fn supported(&self) -> bool {
        !self.name.starts_with('.')
            && self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && self.model["sha256"].is_string()
            && ModelSpec::parse(&self.model.to_string(), &self.name).is_ok()
    }
}

/// What `<models-dir>/<name>` holds, compared with the packages of the manifest.
#[derive(Debug, PartialEq)]
enum Installed {
    /// No directory, or one without model.onnx.
    Missing,
    Version(u64),
    /// Edited, or not from a package.
    Modified,
}

struct Catalog {
    agent: ureq::Agent,
    base: String,
    packages: Vec<Package>,
}

impl Catalog {
    fn fetch() -> Result<Catalog> {
        let agent = update::agent()?;
        let base = format!("{}/models", Endpoints::from_env().download);
        let url = format!("{base}/manifest.json");
        let bad = |e: String| Error::new(ERR_NETWORK, format!("manifest.json: {e}"));
        let bytes = update::download(&agent, &url, MAX_MANIFEST_BYTES).map_err(bad)?;
        let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|e| bad(e.to_string()))?;
        if manifest.manifest != 1 {
            return Err(Error::new(
                ERR_UPDATE_FAILED,
                format!(
                    "manifest.json version {} is not supported; run censoria update",
                    manifest.manifest
                ),
            ));
        }
        Ok(Catalog {
            agent,
            base,
            packages: manifest.models,
        })
    }

    fn versions<'a, 'n>(
        &'a self,
        name: &'n str,
    ) -> impl Iterator<Item = &'a Package> + use<'a, 'n> {
        self.packages.iter().filter(move |p| p.name == name)
    }

    /// The newest version of a model that this binary can run.
    fn latest(&self, name: &str) -> Option<&Package> {
        self.versions(name)
            .filter(|p| p.supported())
            .max_by_key(|p| p.version)
    }

    fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.packages.iter().map(|p| p.name.as_str()).collect();
        names.sort();
        names.dedup();
        names
    }

    fn find(&self, name: &str) -> Result<&Package> {
        self.latest(name).ok_or_else(|| {
            let why = match self.versions(name).next() {
                Some(_) => "needs a newer censoria; run censoria update".into(),
                None => format!("is not published; available: {}", self.names().join(", ")),
            };
            Error::new(ERR_INVALID_REQUEST, format!("model {name:?} {why}"))
        })
    }

    fn installed(&self, dir: &Path, name: &str) -> Installed {
        let dir = dir.join(name);
        let Ok(onnx) = std::fs::read(dir.join(MODEL_FILE)) else {
            return match dir.join(MODEL_FILE).exists() {
                true => Installed::Modified, // unreadable: never assume it can be replaced
                false => Installed::Missing,
            };
        };
        let spec: Option<Value> = std::fs::read(dir.join(SPEC_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        self.versions(name)
            .find(|p| Some(&p.model) == spec.as_ref())
            .filter(|p| p.model["sha256"] == hex(&Sha256::digest(&onnx)))
            .map_or(Installed::Modified, |p| Installed::Version(p.version))
    }

    /// Downloads a package, checks its SHA-256, and moves its files into the models directory.
    fn fetch_into(&self, p: &Package, dir: &Path) -> Result<PathBuf> {
        let asset = format!("{}-v{}.tar.gz", p.name, p.version);
        let archive = update::download(
            &self.agent,
            &format!("{}/{asset}", self.base),
            update::MAX_ARCHIVE_BYTES,
        )
        .map_err(|e| Error::new(ERR_NETWORK, format!("{asset}: {e}")))?;
        update::check_sha256(&archive, &p.sha256, &asset)?;
        let dest = dir.join(&p.name);
        update::install_tree(
            |staging| update::unpack_tar(&archive, staging),
            dir,
            &p.name,
            &dest,
            |files| match [SPEC_FILE, MODEL_FILE]
                .iter()
                .find(|f| !files.contains(&PathBuf::from(f)))
            {
                Some(f) => Err(Error::new(
                    ERR_UPDATE_FAILED,
                    format!("{asset}: {f} is missing"),
                )),
                None => Ok(()),
            },
        )?;
        Ok(dest)
    }

    fn install(&self, o: &Opts, name: &str) -> Result<Value> {
        let p = self.find(name)?;
        match self.installed(&o.models_dir, name) {
            Installed::Version(v) if v == p.version => {
                return Ok(json!({ "installed": false, "version": v, "reason": "up_to_date" }))
            }
            Installed::Version(v) if !o.force => {
                return Err(Error::new(
                    ERR_MODEL_EXISTS,
                    format!("{name} v{v} is installed; run censoria models update {name}"),
                ))
            }
            Installed::Modified if !o.force => {
                return Err(Error::new(
                    ERR_MODEL_EXISTS,
                    format!(
                        "{name} was edited or did not come from a package; --force replaces it"
                    ),
                ))
            }
            _ => {}
        }
        let path = self.fetch_into(p, &o.models_dir)?;
        Ok(json!({
            "installed": true, "version": p.version, "path": path.display().to_string(),
        }))
    }

    fn update(&self, o: &Opts, name: &str) -> Result<Value> {
        let p = self.find(name)?;
        let state = self.installed(&o.models_dir, name);
        let version = match state {
            Installed::Version(v) => json!(v),
            _ => Value::Null,
        };
        let reason = match state {
            Installed::Version(v) if v == p.version => Some("up_to_date"),
            Installed::Version(v) if v > p.version => Some("newer_than_latest"),
            Installed::Modified if !o.force => Some("modified"),
            _ => None,
        };
        if o.check || reason.is_some() {
            let mut data = json!({ "version": version, "latest_version": p.version });
            match o.check {
                true => data["update_available"] = json!(reason.is_none()),
                false => data["updated"] = json!(false),
            }
            if let Some(r) = reason {
                data["reason"] = json!(r);
            }
            return Ok(data);
        }
        let path = self.fetch_into(p, &o.models_dir)?;
        Ok(json!({
            "updated": true, "previous_version": version, "new_version": p.version,
            "path": path.display().to_string(),
        }))
    }

    fn available(&self, dir: &Path) -> Value {
        let models: Vec<Value> = self
            .names()
            .into_iter()
            .filter_map(|name| {
                let latest = self.latest(name);
                let p = latest.or_else(|| self.versions(name).max_by_key(|p| p.version))?;
                let state = self.installed(dir, name);
                let spec = ModelSpec::parse(&p.model.to_string(), name).ok();
                Some(json!({
                    "name": name,
                    "version": p.version,
                    "supported": latest.is_some(),
                    "categories": spec.map(|s| s.categories),
                    "license": p.license,
                    "size": p.size,
                    "source": p.model["source"],
                    "installed": state != Installed::Missing,
                    "installed_version": match state {
                        Installed::Version(v) => Some(v),
                        _ => None,
                    },
                }))
            })
            .collect();
        json!({ "models_dir": dir.display().to_string(), "models": models })
    }
}

/// Runs `censoria models <action> [name]...`; install and update print one line per model.
pub fn run(o: &Opts) -> i32 {
    let (action, names) = (o.files[0].as_str(), &o.files[1..]);
    let usage = |msg: String| fail(&Error::new(ERR_INVALID_REQUEST, msg));
    match action {
        "available" if !names.is_empty() => {
            return usage(format!("unexpected argument {:?}", names[0]))
        }
        "install" if names.is_empty() => {
            return usage("models install needs a name; see censoria models available".into())
        }
        "available" | "install" | "update" => {}
        _ => {
            return usage(format!(
                "unknown models command {action:?} (available, install, update)"
            ))
        }
    }
    // update takes what is installed: every model, or the names given
    let present = match action {
        "update" => match list_dirs(&o.models_dir) {
            Ok(p) => p,
            Err(e) => return fail(&e),
        },
        _ => Vec::new(),
    };
    let catalog = match Catalog::fetch() {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    if action == "available" {
        print_line(&json!({ "ok": true, "data": catalog.available(&o.models_dir) }));
        return 0;
    }
    let all = names.is_empty();
    let mut code = 0;
    for name in if all { &present } else { names } {
        let result = if action == "install" {
            catalog.install(o, name)
        } else if !present.contains(name) {
            Err(Error::new(
                ERR_INVALID_REQUEST,
                format!("model {name:?} is not installed; run censoria models install {name}"),
            ))
        } else if all && catalog.versions(name).next().is_none() {
            let done = if o.check {
                "update_available"
            } else {
                "updated"
            };
            Ok(json!({ done: false, "reason": "not_published" }))
        } else {
            catalog.update(o, name)
        };
        print_line(&match result {
            Ok(data) => json!({ "model": name, "ok": true, "data": data }),
            Err(e) => {
                code = 1;
                json!({ "model": name, "ok": false, "error": e.to_json() })
            }
        });
    }
    code
}
