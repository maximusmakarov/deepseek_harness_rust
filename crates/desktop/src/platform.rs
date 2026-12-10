//! Desktop conveniences: diagnostics export, notifications and opening URLs,
//! folders, terminals; plus the loopback health probe.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::*;

pub(crate) fn export_diagnostics() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let home = home_dir();
    let profile = current_profile(&home);
    let stamp = now_seconds();
    let directory = home.join(format!("diagnostics-{stamp}"));
    std::fs::create_dir_all(&directory)?;
    let mut info = String::new();
    info.push_str(&format!("dshr-desktop {}\n", env!("CARGO_PKG_VERSION")));
    info.push_str(&format!("profile: {profile}\n"));
    info.push_str(&format!("home: {}\n", home.display()));
    info.push_str(&format!("cwd: {}\n", std::env::current_dir()?.display()));
    info.push_str(&format!("os: {}\n", std::env::consts::OS));
    info.push_str(&format!("arch: {}\n", std::env::consts::ARCH));
    if let Ok(output) = Command::new("sw_vers").output() {
        info.push_str(&String::from_utf8_lossy(&output.stdout));
    }
    std::fs::write(directory.join("system-info.txt"), info)?;
    if home.join("desktop.log").is_file() {
        let _ = std::fs::copy(home.join("desktop.log"), directory.join("desktop.log"));
    }
    if let Ok(binary) = find_binary()
        && let Ok(output) = Command::new(binary).arg("doctor").output()
    {
        std::fs::write(directory.join("doctor.txt"), output.stdout)?;
        std::fs::write(directory.join("doctor.err"), output.stderr)?;
    }
    let archive = home.join(format!("dshr-diagnostics-{stamp}.tar.gz"));
    let status = Command::new("tar")
        .args([
            "-czf",
            &archive.display().to_string(),
            "-C",
            &directory.display().to_string(),
            ".",
        ])
        .status()?;
    if !status.success() {
        return Err("tar failed".into());
    }
    let _ = std::fs::remove_dir_all(&directory);
    open_reveal(&archive);
    Ok(archive)
}

pub(crate) fn notify(title: &str, body: &str) {
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            body.replace('"', "'"),
            title.replace('"', "'")
        );
        let _ = Command::new("osascript").args(["-e", &script]).status();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("notify-send").args([title, body]).status();
    }
    #[cfg(not(unix))]
    {
        eprintln!("{title}: {body}");
    }
}

pub(crate) fn open_reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg("-R").arg(path).status();
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .status();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .status();
}

pub(crate) fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).status();
    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd").args(["/C", "start", "", url]).status();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(url).status();
}

pub(crate) fn open_terminal(home: &Path, profile: &str) {
    let folder = load_desktop_folder(home).unwrap_or_else(|| home.to_path_buf());
    let script = write_terminal_script(home, profile, &folder);
    #[cfg(target_os = "macos")]
    if let Ok(script) = &script {
        let _ = Command::new("open")
            .arg("-a")
            .arg("Terminal")
            .arg(script)
            .status();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = profile;
        let _ = Command::new("cmd")
            .args([
                "/C",
                "start",
                "cmd",
                "/K",
                &format!("cd /d {}", folder.display()),
            ])
            .status();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Ok(script) = &script {
        let _ = Command::new("x-terminal-emulator")
            .args(["-e", script.to_str().unwrap_or_default()])
            .status();
    }
}

pub(crate) fn write_terminal_script(
    home: &Path,
    profile: &str,
    folder: &Path,
) -> Result<PathBuf, String> {
    let bin = home.join("bin");
    let _ = cli::write_shim(home, profile);
    let script = home.join("terminal.sh");
    let contents = format!(
        "#!/bin/sh\ncd \"{}\"\nexport DSHR_HOME=\"{}\"\nexport PATH=\"{}:$PATH\"\nexec \"${{SHELL:-/bin/sh}}\" -l\n",
        folder.display(),
        home.display(),
        bin.display()
    );
    std::fs::write(&script, contents).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| error.to_string())?;
    }
    Ok(script)
}

pub(crate) fn check_server(folder: Option<&Path>) -> Result<String, Box<dyn std::error::Error>> {
    let home = home_dir();
    let settings = load_server_settings(&home);
    if settings.mode != "local" {
        let url = settings
            .url
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or("attach mode: no server URL (desktop-server.json or DSHR_DESKTOP_SERVER_URL)")?;
        attach_health(url)?;
        return Ok(window_url(url, settings.token.as_deref().unwrap_or("")));
    }
    let profile = current_profile(&home);
    let provider = ensure_provider(&home)?;
    let (port, _token, mut child) = start_server(&home, &profile, folder, provider.as_ref())?;
    let _ = child.kill();
    let _ = child.wait();
    Ok(format!("http://127.0.0.1:{port}/?token=…"))
}
