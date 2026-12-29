//! `censoria update`: replaces the installed release archive with the latest release.
//!
//! Queries the GitHub release API, compares versions, downloads `checksums.sha256` and the
//! archive, checks the SHA-256, then swaps the files. A release is an archive (binary, ONNX
//! Runtime library, models), so every file of the archive is replaced in the directory of
//! the running binary; files that are not in the archive (models the user added) are left alone.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::errors::{Error, Result, ERR_NETWORK, ERR_UPDATE_FAILED};
use crate::model::{MODEL_FILE, SPEC_FILE};
use crate::{platform, VERSION_TAG};

const REPO: &str = "Irithell/censoria";
const USER_AGENT: &str = "censoria-updater";
/// Caps on what is held in memory before the SHA-256 check (archives and model packages are 20 to 100 MB).
const MAX_CHECKSUMS_BYTES: u64 = 64 << 10;
pub const MAX_ARCHIVE_BYTES: u64 = 512 << 20;
const MAX_API_BYTES: u64 = 4 << 20;

#[cfg(windows)]
pub const ARCHIVE_EXT: &str = "zip";
#[cfg(not(windows))]
pub const ARCHIVE_EXT: &str = "tar.gz";

/// Where releases are read from. The environment overrides exist for the tests, which
/// serve a fake release from a local HTTP server.
pub struct Endpoints {
    api: String,
    pub download: String,
}

impl Endpoints {
    pub fn from_env() -> Endpoints {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        Endpoints {
            api: var("CENSORIA_UPDATE_API")
                .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}")),
            download: var("CENSORIA_UPDATE_DOWNLOAD")
                .unwrap_or_else(|| format!("https://github.com/{REPO}/releases/download")),
        }
    }
}

pub fn run(check: bool) -> Result<Value> {
    remove_stale_executable();
    let agent = agent()?;
    let ends = Endpoints::from_env();
    let latest = latest_tag(&agent, &ends.api, VERSION_TAG)?;
    let reason = skip_reason(VERSION_TAG, &latest);

    if check {
        let mut data = json!({
            "version": VERSION_TAG,
            "latest_version": latest,
            "update_available": reason.is_none(),
        });
        if let Some(r) = reason {
            data["reason"] = json!(r);
        }
        return Ok(data);
    }
    if let Some(r) = reason {
        return Ok(json!({
            "updated": false, "version": VERSION_TAG, "latest_version": latest, "reason": r,
        }));
    }

    let asset = format!("censoria-{}.{ARCHIVE_EXT}", platform());
    let base = format!("{}/{latest}", ends.download);
    let checksums = download(
        &agent,
        &format!("{base}/checksums.sha256"),
        MAX_CHECKSUMS_BYTES,
    )
    .map_err(|e| Error::new(ERR_NETWORK, format!("checksums.sha256: {e}")))?;
    let expected = parse_checksum(&String::from_utf8_lossy(&checksums), &asset)
        .ok_or_else(|| Error::new(ERR_UPDATE_FAILED, format!("checksum not found for {asset}")))?;
    let archive = download(&agent, &format!("{base}/{asset}"), MAX_ARCHIVE_BYTES)
        .map_err(|e| Error::new(ERR_NETWORK, format!("{asset}: {e}")))?;
    check_sha256(&archive, &expected, &asset)?;

    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| Error::new(ERR_UPDATE_FAILED, format!("locating the executable: {e}")))?;
    let dir = exe.parent().unwrap_or(Path::new("."));
    install_archive(&archive, dir, &exe)?;
    Ok(json!({
        "updated": true,
        "previous_version": VERSION_TAG,
        "new_version": latest,
        "path": exe.display().to_string(),
    }))
}

pub fn check_sha256(data: &[u8], expected: &str, asset: &str) -> Result<()> {
    let actual = crate::model::hex(&Sha256::digest(data));
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(Error::new(
            ERR_UPDATE_FAILED,
            format!("checksum mismatch for {asset}: expected {expected}, got {actual}"),
        ));
    }
    Ok(())
}

pub fn agent() -> Result<ureq::Agent> {
    use ureq::tls::{Certificate, RootCerts, TlsConfig};
    // ring instead of aws-lc-rs keeps the Android and Windows builds free of CMake. rustls
    // deprecates it only for lacking post-quantum key exchange; the archive is checked by
    // SHA-256 anyway.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let mut tls = TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(provider));
    // SSL_CERT_FILE replaces the bundled Mozilla roots, as in Go and OpenSSL (corporate proxies).
    if let Some(path) = std::env::var_os("SSL_CERT_FILE").filter(|p| !p.is_empty()) {
        let pem = std::fs::read(&path).map_err(|e| {
            Error::new(
                ERR_NETWORK,
                format!("SSL_CERT_FILE {}: {e}", Path::new(&path).display()),
            )
        })?;
        let certs: Vec<Certificate<'static>> = ureq::tls::parse_pem(&pem)
            .filter_map(|item| match item {
                Ok(ureq::tls::PemItem::Certificate(c)) => Some(c),
                _ => None,
            })
            .collect();
        if certs.is_empty() {
            return Err(Error::new(
                ERR_NETWORK,
                format!(
                    "SSL_CERT_FILE {} has no certificates",
                    Path::new(&path).display()
                ),
            ));
        }
        tls = tls.root_certs(RootCerts::new_with_certs(&certs));
    }
    Ok(ureq::Agent::config_builder()
        .tls_config(tls.build())
        .user_agent(USER_AGENT)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .build()
        .new_agent())
}

/// The tag of the newest release. A pre-release build also considers pre-releases, so a
/// release candidate can move to the next candidate or to the stable release.
fn latest_tag(agent: &ureq::Agent, api: &str, installed: &str) -> Result<String> {
    let prerelease = parse_version(installed).is_some_and(|(_, pre)| !pre.is_empty());
    if !prerelease {
        let rel = api_get(agent, &format!("{api}/releases/latest"))?;
        return rel["tag_name"]
            .as_str()
            .map(String::from)
            .ok_or_else(|| Error::new(ERR_NETWORK, "release metadata has no tag_name"));
    }
    let list = api_get(agent, &format!("{api}/releases?per_page=30"))?;
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["draft"] != true)
        .filter_map(|r| r["tag_name"].as_str())
        .filter(|t| parse_version(t).is_some())
        .max_by(|a, b| compare_versions(a, b).unwrap_or(std::cmp::Ordering::Equal))
        .map(String::from)
        .ok_or_else(|| Error::new(ERR_NETWORK, "no release found"))
}

fn api_get(agent: &ureq::Agent, url: &str) -> Result<Value> {
    let mut req = agent
        .get(url)
        .header("Accept", "application/vnd.github+json");
    // Only API requests carry the token; downloads may be redirected to other hosts.
    if let Some(token) = std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty()) {
        req = req.header("Authorization", format!("Bearer {token}"));
    }
    let mut resp = req
        .call()
        .map_err(|e| Error::new(ERR_NETWORK, format!("querying the latest release: {e}")))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(Error::new(ERR_NETWORK, status_message(&resp, status)));
    }
    resp.body_mut()
        .with_config()
        .limit(MAX_API_BYTES)
        .read_to_vec()
        .map_err(|e| e.to_string())
        .and_then(|body| serde_json::from_slice(&body).map_err(|e| e.to_string()))
        .map_err(|e| Error::new(ERR_NETWORK, format!("reading release metadata: {e}")))
}

/// Names the wait when the unauthenticated API limit (60 requests per hour) is spent.
fn status_message(resp: &ureq::http::Response<ureq::Body>, status: u16) -> String {
    let header = |k: &str| resp.headers().get(k).and_then(|v| v.to_str().ok());
    let limited = (status == 403 || status == 429) && header("x-ratelimit-remaining") == Some("0");
    match header("x-ratelimit-reset").and_then(|v| v.parse::<u64>().ok()) {
        Some(reset) if limited => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let minutes = reset.saturating_sub(now).div_ceil(60).max(1);
            format!(
                "GitHub API rate limit exceeded; try again in {minutes} min, or set GITHUB_TOKEN"
            )
        }
        _ if status == 404 => "no published release found (release API returned 404)".into(),
        _ => format!("release API returned status {status}"),
    }
}

pub fn download(agent: &ureq::Agent, url: &str, max: u64) -> std::result::Result<Vec<u8>, String> {
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(format!("unexpected status {status}"));
    }
    let mut data = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(max + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > max {
        return Err(format!("download exceeds {max} bytes"));
    }
    Ok(data)
}

pub fn parse_checksum(checksums: &str, asset: &str) -> Option<String> {
    checksums.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        match (fields.next(), fields.next(), fields.next()) {
            (Some(hash), Some(name), None) if name.trim_start_matches('*') == asset => {
                Some(hash.to_ascii_lowercase())
            }
            _ => None,
        }
    })
}

/// Why `installed` must not be replaced by `latest`, or None when latest is newer.
/// Local builds ("dev") are never replaced.
pub fn skip_reason(installed: &str, latest: &str) -> Option<&'static str> {
    use std::cmp::Ordering::*;
    match compare_versions(latest, installed) {
        None if parse_version(installed).is_none() => Some("dev_build"),
        None => Some("unrecognized_latest"),
        Some(Equal) => Some("up_to_date"),
        Some(Less) => Some("newer_than_latest"),
        Some(Greater) => None,
    }
}

/// Parses `vMAJOR.MINOR.PATCH[-pre]`.
fn parse_version(v: &str) -> Option<([u64; 3], &str)> {
    let v = v.strip_prefix('v')?;
    let (core, pre) = v.split_once('-').unwrap_or((v, ""));
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((out, pre))
}

/// Compares two version tags; None when either does not parse. A pre-release is lower
/// than the release of the same core.
/// shortcut: pre-release suffixes compare as whole strings (rc.10 < rc.9);
/// compare numeric parts if tags ever reach rc.10.
pub fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering::*;
    let ((ac, ap), (bc, bp)) = (parse_version(a)?, parse_version(b)?);
    Some(ac.cmp(&bc).then(match (ap.is_empty(), bp.is_empty()) {
        (true, true) => Equal,
        (true, false) => Greater,
        (false, true) => Less,
        (false, false) => ap.cmp(bp),
    }))
}

fn install_archive(archive: &[u8], dir: &Path, exe: &Path) -> Result<()> {
    let exe_name = exe.file_name().unwrap_or_default();
    install_tree(
        |staging| unpack(archive, staging),
        dir,
        &format!("censoria-{}", platform()),
        dir,
        |files| {
            if !files.iter().any(|f| f.as_os_str() == exe_name) {
                return Err(Error::new(
                    ERR_UPDATE_FAILED,
                    "archive: the censoria binary is missing",
                ));
            }
            // an installed model is left as it is; censoria models update replaces it
            files.retain(|f| !in_installed_model(dir, f));
            // the binary goes last: a failure before it leaves the old binary in place to retry
            files.sort_by_key(|f| f.as_os_str() == exe_name);
            Ok(())
        },
    )
}

/// Whether `file`, relative to `dir`, belongs to a model that already has its two files there.
fn in_installed_model(dir: &Path, file: &Path) -> bool {
    let model: PathBuf = file.components().take(2).collect();
    file.starts_with("models")
        && [SPEC_FILE, MODEL_FILE]
            .iter()
            .all(|f| dir.join(&model).join(f).is_file())
}

/// Unpacks an archive into a staging directory inside `parent`, then moves every file under
/// its `root` directory into `dest`, after `check` accepts the list. Each replaced file is
/// kept as `<file>.old` until all moves succeed, so a failure puts the previous files back.
pub fn install_tree(
    unpack: impl FnOnce(&Path) -> std::io::Result<()>,
    parent: &Path,
    root: &str,
    dest: &Path,
    check: impl FnOnce(&mut Vec<PathBuf>) -> Result<()>,
) -> Result<()> {
    let fail = |what: &str, e: &dyn std::fmt::Display| {
        Error::new(ERR_UPDATE_FAILED, format!("{what}: {e}"))
    };
    let staging = parent.join(format!(".censoria-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| fail("creating the staging directory", &e))?;
    let result = (|| {
        unpack(&staging).map_err(|e| fail("unpacking the archive", &e))?;
        let root = staging.join(root);
        let mut files = Vec::new();
        collect_files(&root, &mut files).map_err(|e| fail("reading the archive", &e))?;
        check(&mut files)?;
        replace_files(&root, dest, &files)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

pub fn unpack_tar(archive: &[u8], dest: &Path) -> std::io::Result<()> {
    // unpack_in refuses entries with absolute paths or `..`
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar.entries()? {
        entry?.unpack_in(dest)?;
    }
    Ok(())
}

#[cfg(not(windows))]
use unpack_tar as unpack;

#[cfg(windows)]
fn unpack(archive: &[u8], dest: &Path) -> std::io::Result<()> {
    // extract refuses entries that would land outside dest
    zip::ZipArchive::new(std::io::Cursor::new(archive))
        .and_then(|mut z| z.extract(dest))
        .map_err(std::io::Error::other)
}

/// Relative paths of every regular file under `root`.
fn collect_files(root: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    fn walk(root: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(root.join(rel))? {
            let entry = entry?;
            let path = rel.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                walk(root, &path, out)?;
            } else {
                out.push(path);
            }
        }
        Ok(())
    }
    walk(root, Path::new(""), out)
}

fn old_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".old");
    s.into()
}

fn replace_files(from: &Path, to: &Path, files: &[PathBuf]) -> Result<()> {
    let mut done: Vec<(PathBuf, bool)> = Vec::new(); // (destination, had a previous file)
    let mut step = |rel: &PathBuf| -> std::io::Result<()> {
        let dest = to.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let existed = dest.exists();
        if existed {
            let old = old_path(&dest);
            let _ = std::fs::remove_file(&old);
            // a running binary cannot be overwritten on Windows, but it can be renamed
            std::fs::rename(&dest, &old)?;
        }
        if let Err(e) = std::fs::rename(from.join(rel), &dest) {
            if existed {
                let _ = std::fs::rename(old_path(&dest), &dest);
            }
            return Err(e);
        }
        done.push((dest, existed));
        Ok(())
    };
    for rel in files {
        if let Err(e) = step(rel) {
            for (dest, existed) in done.iter().rev() {
                let _ = std::fs::remove_file(dest);
                if *existed {
                    let _ = std::fs::rename(old_path(dest), dest);
                }
            }
            return Err(Error::new(
                ERR_UPDATE_FAILED,
                format!(
                    "replacing {}: {e}; the previous files were restored",
                    to.join(rel).display()
                ),
            ));
        }
    }
    for (dest, existed) in &done {
        if *existed {
            // fails for the running binary on Windows; removed by the next update
            let _ = std::fs::remove_file(old_path(dest));
        }
    }
    Ok(())
}

/// Deletes the `.old` binary a previous Windows update could not delete while it ran.
fn remove_stale_executable() {
    if let Ok(exe) = std::env::current_exe().and_then(|p| p.canonicalize()) {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering::*;

    #[test]
    fn versions_compare_by_core_then_prerelease() {
        assert_eq!(compare_versions("v0.1.1", "v0.1.0"), Some(Greater));
        assert_eq!(compare_versions("v0.1.0", "v0.1.0-rc.1"), Some(Greater));
        assert_eq!(
            compare_versions("v0.1.0-rc.2", "v0.1.0-rc.1"),
            Some(Greater)
        );
        assert_eq!(compare_versions("v1.0.0", "v0.99.99"), Some(Greater));
        assert_eq!(compare_versions("v0.1", "v0.1.0"), None);
        assert_eq!(compare_versions("0.1.0", "v0.1.0"), None);
        assert_eq!(compare_versions("models", "v0.1.0"), None);
    }

    #[test]
    fn skip_reasons() {
        assert_eq!(skip_reason("dev", "v0.1.0"), Some("dev_build"));
        assert_eq!(skip_reason("v0.1.0", "v0.1.0"), Some("up_to_date"));
        assert_eq!(skip_reason("v0.2.0", "v0.1.0"), Some("newer_than_latest"));
        assert_eq!(
            skip_reason("v0.1.0", "garbage"),
            Some("unrecognized_latest")
        );
        assert_eq!(skip_reason("v0.1.0-rc.1", "v0.1.0"), None);
    }

    #[test]
    fn checksum_lines() {
        let sums = "AB12  censoria-linux-amd64.tar.gz\ncd34 *install.sh\nbad line here\n";
        assert_eq!(
            parse_checksum(sums, "censoria-linux-amd64.tar.gz").as_deref(),
            Some("ab12")
        );
        assert_eq!(parse_checksum(sums, "install.sh").as_deref(), Some("cd34"));
        assert_eq!(parse_checksum(sums, "censoria-linux-arm64.tar.gz"), None);
    }

    #[test]
    fn replace_restores_on_failure() {
        let base = std::env::temp_dir().join(format!("censoria-replace-{}", std::process::id()));
        let (from, to) = (base.join("from"), base.join("to"));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(from.join("models/a")).unwrap();
        std::fs::create_dir_all(to.join("models/mine")).unwrap();
        std::fs::write(from.join("lib"), "new lib").unwrap();
        std::fs::write(from.join("models/a/model.json"), "new a").unwrap();
        std::fs::write(to.join("lib"), "old lib").unwrap();
        std::fs::write(to.join("models/mine/model.json"), "mine").unwrap();

        // "missing" is not in the staging directory, so its move fails after lib moved
        let files = [PathBuf::from("lib"), PathBuf::from("missing")];
        assert!(replace_files(&from, &to, &files).is_err());
        assert_eq!(std::fs::read_to_string(to.join("lib")).unwrap(), "old lib");
        assert!(!old_path(&to.join("lib")).exists());

        std::fs::write(from.join("lib"), "new lib").unwrap();
        let files = [PathBuf::from("lib"), PathBuf::from("models/a/model.json")];
        replace_files(&from, &to, &files).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("lib")).unwrap(), "new lib");
        assert_eq!(
            std::fs::read_to_string(to.join("models/a/model.json")).unwrap(),
            "new a"
        );
        assert_eq!(
            std::fs::read_to_string(to.join("models/mine/model.json")).unwrap(),
            "mine"
        );
        assert!(!old_path(&to.join("lib")).exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn installs_a_release_archive() {
        let base = std::env::temp_dir().join(format!("censoria-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("models/mine")).unwrap();
        std::fs::write(base.join("censoria"), "old binary").unwrap();
        std::fs::write(base.join("models/mine/model.json"), "mine").unwrap();
        // `kept` is complete; `broken` lost its model.onnx
        for (path, body) in [
            ("models/kept/model.json", "edited"),
            ("models/kept/model.onnx", "old"),
            ("models/broken/model.json", "old"),
        ] {
            std::fs::create_dir_all(base.join(path).parent().unwrap()).unwrap();
            std::fs::write(base.join(path), body).unwrap();
        }

        let root = format!("censoria-{}", platform());
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        for (path, body) in [
            ("censoria", "new binary"),
            ("models/a/model.json", "a"),
            ("models/kept/model.json", "new"),
            ("models/kept/model.onnx", "new"),
            ("models/kept/LICENSE", "new"),
            ("models/broken/model.json", "new"),
            ("models/broken/model.onnx", "new"),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(&mut header, format!("{root}/{path}"), body.as_bytes())
                .unwrap();
        }
        let archive = tar.into_inner().unwrap().finish().unwrap();

        install_archive(&archive, &base, &base.join("censoria")).unwrap();
        let read = |p: &str| std::fs::read_to_string(base.join(p)).unwrap();
        assert_eq!(read("censoria"), "new binary");
        assert_eq!(read("models/a/model.json"), "a");
        assert_eq!(read("models/mine/model.json"), "mine");
        assert_eq!(read("models/kept/model.json"), "edited");
        assert_eq!(read("models/kept/model.onnx"), "old");
        assert!(!base.join("models/kept/LICENSE").exists());
        assert_eq!(read("models/broken/model.json"), "new");
        assert_eq!(read("models/broken/model.onnx"), "new");
        let left: Vec<_> = std::fs::read_dir(&base)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.starts_with('.') || n.ends_with(".old"))
            .collect();
        assert!(left.is_empty(), "leftovers: {left:?}");

        // an archive without the binary is refused and changes nothing
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(1);
        header.set_cksum();
        tar.append_data(&mut header, format!("{root}/lib"), &b"x"[..])
            .unwrap();
        let archive = tar.into_inner().unwrap().finish().unwrap();
        assert!(install_archive(&archive, &base, &base.join("censoria")).is_err());
        assert!(!base.join("lib").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
