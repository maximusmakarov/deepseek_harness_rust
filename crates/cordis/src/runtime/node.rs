//! Node runtime provisioning for the Cordis sidecar.
//!
//! Order: `DSHR_NODE`, an installed `node` pack, a pinned pack downloaded once
//! (the official desktop bundles Node, so plugins must not depend on the user's
//! toolchain). `DSHR_RUNTIME_AUTO=0` keeps the old PATH-only behaviour; a failed
//! download falls back to `node` from PATH with a warning.

use std::fs;
use std::path::{Path, PathBuf};

use dshr_core::{DshrError, Result};

use super::{
    InstallRequest, Installed, NODE_ENGINE, NodePackSpec, current_version, install, nanos,
    node_pack_spec, read_receipt, version_dir,
};

/// Absolute executable path of the active pack of `engine`.
pub fn current_program(home: &Path, engine: &str) -> Option<PathBuf> {
    let version = current_version(home, engine).ok()??;
    let receipt = read_receipt(home, engine, &version).ok()?;
    let program = version_dir(home, engine, &version).join(&receipt.bin);
    program.is_file().then_some(program)
}

/// Program the Cordis sidecar runs: `DSHR_NODE`, the `node` pack, or `node`.
#[must_use]
pub fn node_program(home: &Path) -> String {
    if let Ok(value) = std::env::var("DSHR_NODE")
        && !value.trim().is_empty()
    {
        return value;
    }
    match ensure_node(home) {
        Some(program) => program.display().to_string(),
        None => NODE_ENGINE.to_owned(),
    }
}

/// Resolves the Node executable for the Cordis sidecar: `DSHR_NODE`, then an
/// installed runtime pack, then a pinned pack downloaded once (the official
/// desktop bundles Node, so plugins must not depend on the user's toolchain).
/// Set `DSHR_RUNTIME_AUTO=0` to keep the old PATH-only behaviour; a failed
/// download falls back to `node` from PATH with a warning.
#[must_use]
pub fn ensure_node(home: &Path) -> Option<PathBuf> {
    if let Some(program) = current_program(home, NODE_ENGINE) {
        return Some(program);
    }
    let auto = std::env::var("DSHR_RUNTIME_AUTO")
        .map(|value| !(value == "0" || value.eq_ignore_ascii_case("false")))
        .unwrap_or(true);
    if !auto {
        return None;
    }
    let spec = node_pack_spec(std::env::consts::OS, std::env::consts::ARCH)?;
    match download_pack(home, &spec) {
        Ok(installed) => {
            eprintln!(
                "dshr: installed node {} runtime pack at {}",
                spec.version,
                installed.dir.display()
            );
            current_program(home, NODE_ENGINE)
        }
        Err(error) => {
            eprintln!("dshr: node runtime pack unavailable ({error}); using node from PATH");
            None
        }
    }
}

/// Downloads a pack to a temporary file, verifies its pinned sha256 by
/// installing it, and removes the download in every outcome.
pub(crate) fn download_pack(home: &Path, spec: &NodePackSpec) -> Result<Installed> {
    let dir = home.join("runtimes");
    fs::create_dir_all(&dir)?;
    let archive = dir.join(format!(
        ".node-download-{}-{}.{}",
        std::process::id(),
        nanos(),
        spec.archive.extension()
    ));
    let download = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "600", "-o"])
        .arg(&archive)
        .arg(&spec.url)
        .output();
    let outcome = match download {
        Ok(output) if output.status.success() => {
            let mut request = InstallRequest::new(
                NODE_ENGINE,
                spec.version.clone(),
                &archive,
                spec.sha256.clone(),
            );
            // Windows packs carry `node.exe` at the root, so the default
            // `bin/node` would never match.
            request.bin = spec.bin.clone();
            install(home, request)
        }
        Ok(output) => Err(DshrError::invalid_input(format!(
            "node pack download failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))),
        Err(error) => Err(DshrError::invalid_input(format!(
            "node pack download failed: {error}"
        ))),
    };
    let _ = fs::remove_file(&archive);
    outcome
}
