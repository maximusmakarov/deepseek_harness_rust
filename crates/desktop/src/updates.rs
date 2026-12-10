//! Desktop updater: channel/status persistence, GitHub Release checks,
//! download, checksum verification and install.
//!
//! Extracted from the desktop root; the Tauri commands stay the same, they are
//! just registered through `updates::` in the handler table.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Settings window: the current updater state (channel, phase, typed error).
#[derive(Debug, PartialEq)]
pub(crate) struct Release {
    pub(crate) version: String,
    pub(crate) url: String,
    pub(crate) macos_zip: Option<String>,
    pub(crate) checksums: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdateChannel {
    Stable,
    Beta,
}

pub(crate) fn channel_path(home: &Path) -> PathBuf {
    home.join("desktop-update-channel")
}

pub(crate) fn load_update_channel(home: &Path) -> UpdateChannel {
    match std::fs::read_to_string(channel_path(home)) {
        Ok(value) if value.trim() == "beta" => UpdateChannel::Beta,
        _ => UpdateChannel::Stable,
    }
}

pub(crate) fn save_update_channel(home: &Path, channel: UpdateChannel) -> Result<(), String> {
    let value = match channel {
        UpdateChannel::Stable => "stable",
        UpdateChannel::Beta => "beta",
    };
    std::fs::write(channel_path(home), format!("{value}\n")).map_err(|error| error.to_string())
}

/// Durable updater state read by the Settings window. `errorKind` is a small
/// closed set (`network`, `disk`, `checksum`, `asset`, `install`, `other`) so
/// the UI can tell "offline" from "no space" without parsing prose.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateStatus {
    pub(crate) channel: String,
    pub(crate) phase: String,
    #[serde(default)]
    pub(crate) version: Option<String>,
    #[serde(default)]
    pub(crate) detail: String,
    #[serde(default)]
    pub(crate) error_kind: Option<String>,
    #[serde(default)]
    pub(crate) updated_at: String,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            channel: "stable".to_owned(),
            phase: "idle".to_owned(),
            version: None,
            detail: "Not checked yet".to_owned(),
            error_kind: None,
            updated_at: String::new(),
        }
    }
}

pub(crate) fn update_status_path(home: &Path) -> PathBuf {
    home.join("desktop-update-state.json")
}

pub(crate) fn load_update_status(home: &Path) -> UpdateStatus {
    let mut status = std::fs::read_to_string(update_status_path(home))
        .ok()
        .and_then(|text| serde_json::from_str::<UpdateStatus>(&text).ok())
        .unwrap_or_default();
    // The channel file is the source of truth (the tray writes it too).
    status.channel = match load_update_channel(home) {
        UpdateChannel::Stable => "stable".to_owned(),
        UpdateChannel::Beta => "beta".to_owned(),
    };
    status
}

pub(crate) fn save_update_status(home: &Path, status: &UpdateStatus) -> Result<(), String> {
    let encoded = serde_json::to_vec_pretty(status).map_err(|error| error.to_string())?;
    std::fs::write(update_status_path(home), encoded).map_err(|error| error.to_string())
}

pub(crate) fn stamp_update_status(
    home: &Path,
    phase: &str,
    version: Option<String>,
    detail: impl Into<String>,
) -> UpdateStatus {
    let mut status = load_update_status(home);
    status.phase = phase.to_owned();
    status.version = version;
    status.detail = detail.into();
    status.error_kind = None;
    status.updated_at = jiff::Timestamp::now().to_string();
    let _ = save_update_status(home, &status);
    status
}

pub(crate) fn fail_update_status(home: &Path, message: &str) -> UpdateStatus {
    let mut status = load_update_status(home);
    status.phase = "error".to_owned();
    status.error_kind = Some(classify_update_error(message).to_owned());
    status.detail = message.to_owned();
    status.updated_at = jiff::Timestamp::now().to_string();
    let _ = save_update_status(home, &status);
    status
}

/// Maps updater failures onto the small set the Settings window renders.
pub(crate) fn classify_update_error(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("checksum") {
        "checksum"
    } else if lower.contains("disk space") || lower.contains("no space") {
        "disk"
    } else if lower.contains("no macos zip")
        || lower.contains("not listed in sha256sums")
        || lower.contains("no downloaded .app")
    {
        "asset"
    } else if lower.contains("curl")
        || lower.contains("http")
        || lower.contains("download failed")
        || lower.contains("network")
        || lower.contains("timed out")
        || lower.contains("github api")
    {
        "network"
    } else if lower.contains("install")
        || lower.contains("app bundle")
        || lower.contains("spawn updater")
    {
        "install"
    } else {
        "other"
    }
}

/// Free bytes from `df -k` (the macOS column is 1024-byte blocks); used as a
/// cheap preflight so a full disk becomes a typed error, not a truncated zip.
pub(crate) fn available_disk_bytes(path: &Path) -> Option<u64> {
    let output = Command::new("df").args(["-k"]).arg(path).output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_df_available(&String::from_utf8_lossy(&output.stdout))
}

pub(crate) fn parse_df_available(text: &str) -> Option<u64> {
    let line = text.lines().nth(1)?;
    let available = line.split_whitespace().nth(3)?;
    available.parse::<u64>().ok().map(|blocks| blocks * 1024)
}

const UPDATE_MIN_FREE_BYTES: u64 = 250 * 1024 * 1024;

pub(crate) fn check_with_status(home: &Path) -> Result<Option<Release>, String> {
    stamp_update_status(home, "checking", None, "Checking GitHub releases");
    match check_for_updates(load_update_channel(home)) {
        Ok(Some(release)) => {
            stamp_update_status(
                home,
                "available",
                Some(release.version.clone()),
                format!("Update {} is available", release.version),
            );
            Ok(Some(release))
        }
        Ok(None) => {
            stamp_update_status(
                home,
                "idle",
                None,
                format!("dshr {} is the latest version", env!("CARGO_PKG_VERSION")),
            );
            Ok(None)
        }
        Err(error) => {
            fail_update_status(home, &error);
            Err(error)
        }
    }
}

pub(crate) fn download_with_status(home: &Path, release: &Release) -> Result<PathBuf, String> {
    if let Some(free) = available_disk_bytes(home)
        && free < UPDATE_MIN_FREE_BYTES
    {
        let error = format!(
            "disk space: only {} MiB free, need at least {} MiB",
            free / (1024 * 1024),
            UPDATE_MIN_FREE_BYTES / (1024 * 1024)
        );
        fail_update_status(home, &error);
        return Err(error);
    }
    stamp_update_status(
        home,
        "downloading",
        Some(release.version.clone()),
        format!("Downloading {}", release.version),
    );
    match download_update(home, release) {
        Ok(path) => {
            stamp_update_status(
                home,
                "ready",
                Some(release.version.clone()),
                format!("Downloaded {} — ready to install", release.version),
            );
            Ok(path)
        }
        Err(error) => {
            fail_update_status(home, &error);
            Err(error)
        }
    }
}

pub(crate) fn install_with_status(home: &Path) -> Result<PathBuf, String> {
    stamp_update_status(home, "installing", None, "Installing the downloaded update");
    match install_downloaded_update(home) {
        Ok(bundle) => {
            stamp_update_status(
                home,
                "installing",
                None,
                format!("Replacing {} and restarting", bundle.display()),
            );
            Ok(bundle)
        }
        Err(error) => {
            fail_update_status(home, &error);
            Err(error)
        }
    }
}

pub(crate) fn fetch_latest_release(channel: UpdateChannel) -> Result<Release, String> {
    let url = match channel {
        UpdateChannel::Stable => {
            "https://api.github.com/repos/maximusmakarov/deepseek_harness_rust/releases/latest"
        }
        UpdateChannel::Beta => {
            "https://api.github.com/repos/maximusmakarov/deepseek_harness_rust/releases?per_page=20"
        }
    };
    let output = Command::new("curl")
        .args(["-fsSL", "-H", "User-Agent: dshr-desktop", url])
        .output()
        .map_err(|error| format!("curl: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "GitHub API HTTP error: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    match channel {
        UpdateChannel::Stable => {
            parse_release(&text).ok_or_else(|| "invalid release payload".to_owned())
        }
        UpdateChannel::Beta => {
            parse_beta_releases(&text).ok_or_else(|| "no release with assets found".to_owned())
        }
    }
}

pub(crate) fn parse_beta_releases(text: &str) -> Option<Release> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value.as_array()?.iter().find_map(|release| {
        let assets = release["assets"].as_array()?;
        if assets.is_empty() {
            return None;
        }
        parse_release(&release.to_string())
    })
}

pub(crate) fn parse_release(text: &str) -> Option<Release> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let tag = value["tag_name"].as_str()?.trim_start_matches('v');
    let url = value["html_url"].as_str()?;
    let mut macos_zip = None;
    let mut checksums = None;
    for asset in value["assets"].as_array().into_iter().flatten() {
        let name = asset["name"].as_str().unwrap_or_default();
        let download = asset["browser_download_url"].as_str();
        if name.ends_with("-macos.zip") {
            macos_zip = download.map(ToOwned::to_owned);
        } else if name == "SHA256SUMS" {
            checksums = download.map(ToOwned::to_owned);
        }
    }
    Some(Release {
        version: tag.to_owned(),
        url: url.to_owned(),
        macos_zip,
        checksums,
    })
}

pub(crate) fn download_update(home: &Path, release: &Release) -> Result<PathBuf, String> {
    let archive_url = release
        .macos_zip
        .as_deref()
        .ok_or_else(|| "release has no macOS zip asset".to_owned())?;
    let name = archive_url.rsplit('/').next().unwrap_or("dshr-macos.zip");
    let directory = home.join("updates").join(&release.version);
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let archive = directory.join(name);
    curl_to(archive_url, &archive)?;
    if let Some(checksums_url) = &release.checksums {
        let sums = directory.join("SHA256SUMS");
        curl_to(checksums_url, &sums)?;
        let text = std::fs::read_to_string(&sums).map_err(|error| error.to_string())?;
        let expected = checksum_for(&text, name)
            .ok_or_else(|| format!("{name} is not listed in SHA256SUMS"))?;
        let actual = sha256_file(&archive)?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err(format!(
                "checksum mismatch for {name}: expected {expected}, got {actual}"
            ));
        }
    }
    let unpacked = directory.join("app");
    std::fs::create_dir_all(&unpacked).map_err(|error| error.to_string())?;
    let status = Command::new("ditto")
        .args([
            "-x",
            "-k",
            &archive.display().to_string(),
            &unpacked.display().to_string(),
        ])
        .status()
        .map_err(|error| format!("ditto: {error}"))?;
    if !status.success() {
        return Err("unzip failed".to_owned());
    }
    find_app(&unpacked).ok_or_else(|| "unpacked archive has no .app".to_owned())
}

pub(crate) fn curl_to(url: &str, destination: &Path) -> Result<(), String> {
    let status = Command::new("curl")
        .args([
            "-fsSL",
            "-H",
            "User-Agent: dshr-desktop",
            url,
            "-o",
            &destination.display().to_string(),
        ])
        .status()
        .map_err(|error| format!("curl: {error}"))?;
    if !status.success() {
        return Err(format!("download failed: {url}"));
    }
    Ok(())
}

pub(crate) fn checksum_for(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64).then(|| hash.to_owned())
    })
}

pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
    for (program, args) in [("shasum", vec!["-a", "256"]), ("sha256sum", Vec::new())] {
        let Ok(output) = Command::new(program).args(&args).arg(path).output() else {
            continue;
        };
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(hash) = text.split_whitespace().next()
                && hash.len() == 64
            {
                return Ok(hash.to_ascii_lowercase());
            }
        }
    }
    Err("no shasum/sha256sum available".to_owned())
}

pub(crate) fn install_downloaded_update(home: &Path) -> Result<PathBuf, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = home;
        return Err("silent install is implemented for macOS .app only".to_owned());
    }
    #[cfg(target_os = "macos")]
    {
        let source = newest_downloaded_app(home)
            .ok_or_else(|| "no downloaded .app found; use Download update… first".to_owned())?;
        let executable =
            std::env::current_exe().map_err(|error| format!("current exe: {error}"))?;
        let target = current_app_bundle(&executable)
            .ok_or_else(|| "the app is not running from a .app bundle".to_owned())?;
        if source == target {
            return Err("downloaded app is the running app".to_owned());
        }
        let helper = home.join("updates").join("install-update.sh");
        let Some(helper_parent) = helper.parent() else {
            return Err("update helper path has no parent".to_owned());
        };
        std::fs::create_dir_all(helper_parent).map_err(|error| error.to_string())?;
        let script = "#!/bin/sh\nPID=$1\nSOURCE=$2\nTARGET=$3\nwhile kill -0 \"$PID\" 2>/dev/null; do sleep 0.2; done\nrm -rf \"$TARGET\"\ncp -R \"$SOURCE\" \"$TARGET\"\nopen \"$TARGET\"\n".to_owned();
        std::fs::write(&helper, script).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
                .map_err(|error| error.to_string())?;
        }
        let child = Command::new("sh")
            .args([
                helper.display().to_string(),
                std::process::id().to_string(),
                source.display().to_string(),
                target.display().to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("spawn updater: {error}"))?;
        // Detach: the helper waits for this process to exit.
        std::mem::forget(child);
        Ok(target)
    }
}

pub(crate) fn newest_downloaded_app(home: &Path) -> Option<PathBuf> {
    let root = home.join("updates");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = std::fs::read_dir(&root).ok()?;
    for entry in entries.flatten() {
        let Some(app) = find_app(&entry.path()) else {
            continue;
        };
        let modified = std::fs::metadata(&app)
            .and_then(|metadata| metadata.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(time, _)| modified > *time) {
            best = Some((modified, app));
        }
    }
    best.map(|(_, path)| path)
}

pub(crate) fn current_app_bundle(executable: &Path) -> Option<PathBuf> {
    let mut path = executable;
    while let Some(parent) = path.parent() {
        if path.extension().and_then(|value| value.to_str()) == Some("app") {
            return Some(path.to_path_buf());
        }
        path = parent;
    }
    None
}

pub(crate) fn find_app(directory: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(directory).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) == Some("app") {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find_app(&path)
        {
            return Some(found);
        }
    }
    None
}

pub(crate) fn check_for_updates(channel: UpdateChannel) -> Result<Option<Release>, String> {
    let release = fetch_latest_release(channel)?;
    if is_newer(env!("CARGO_PKG_VERSION"), &release.version) {
        Ok(Some(release))
    } else {
        Ok(None)
    }
}

pub(crate) fn is_newer(current: &str, latest: &str) -> bool {
    fn version(value: &str) -> (u64, u64, u64) {
        let mut parts = value
            .trim_start_matches('v')
            .split(['.', '-', '+'])
            .take(3)
            .map(|part| part.parse().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    }
    version(latest) > version(current)
}
