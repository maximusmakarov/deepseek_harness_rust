//! Desktop server lifecycle: spawn `dshr serve`, pick a free port, stop it and
//! maintain the small state files (profile, folder, last-good, logs).

use std::path::Path;
use std::process::Child;

use tauri::AppHandle;

use crate::*;

pub(crate) fn start_server(
    home: &Path,
    profile: &str,
    folder: Option<&Path>,
    provider: Option<&ProviderSettings>,
) -> Result<(u16, String, Child), Box<dyn std::error::Error>> {
    let network = load_network_settings(home);
    let port = desktop_port(&network)?;
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let binary = find_binary()?;
    std::fs::create_dir_all(home)?;
    let log_path = home.join("desktop.log");
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let err = log.try_clone()?;
    log_line(
        home,
        &format!(
            "start profile={profile} port={port} bin={} folder={}",
            binary.display(),
            folder.map_or("-".into(), |path| path.display().to_string())
        ),
    );
    let mut command = Command::new(&binary);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    if let Some(environment) = login_env::apply(&mut command) {
        log_line(
            home,
            &format!(
                "login shell environment: {} variables from {}",
                environment.len(),
                environment.shell
            ),
        );
    }
    let safe_mode = plugins_disabled(home);
    let mut arguments = vec![
        "--home".to_owned(),
        home.display().to_string(),
        "--profile".to_owned(),
        profile.to_owned(),
        "serve".to_owned(),
        "--bind".to_owned(),
        network.bind.clone(),
        "--port".to_owned(),
        port.to_string(),
        "--token".to_owned(),
        token.clone(),
    ];
    if safe_mode {
        arguments.push("--safe-mode".to_owned());
    }
    // The desktop Settings page owns the route/model choice for the embedded
    // server, so it passes them as flags; credentials ride in the environment.
    if let Some(provider) = provider {
        if let Some(route) = &provider.provider {
            arguments.push("--provider".to_owned());
            arguments.push(route.clone());
        }
        if let Some(model) = &provider.model {
            arguments.push("--model".to_owned());
            arguments.push(model.clone());
        }
    }
    if let Some(provider) = provider {
        command.envs(&provider.env);
    }
    // The embedded server's web UI must not open the browser onboarding: the
    // desktop Settings window owns sign-in and the key surface.
    command.env("DSHR_DESKTOP", "1");
    let child = command
        .args(&arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err))
        .spawn()?;
    wait_health(port, Duration::from_secs(20))?;
    Ok((port, token, child))
}

pub(crate) fn stop_server(app: &AppHandle) {
    if let Some(state) = app.try_state::<DesktopState>()
        && let Ok(mut slot) = state.server.lock()
        && let Some(mut child) = slot.take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub(crate) fn desktop_port(network: &NetworkSettings) -> Result<u16, Box<dyn std::error::Error>> {
    if let Ok(value) = std::env::var("DSHR_DESKTOP_PORT") {
        let port: u16 = value.parse()?;
        return Ok(port);
    }
    if network.port != 0 {
        return Ok(network.port);
    }
    Ok(free_port()?)
}

pub(crate) fn home_dir() -> PathBuf {
    // An empty DSH_HOME (common in `env VAR= cmd` wrappers) would turn every
    // path into a relative one and scatter state across the working directory.
    if let Some(home) = std::env::var_os("DSH_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(home);
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".dshr"))
        .unwrap_or_else(|| PathBuf::from(".dshr"))
}

pub(crate) fn plugins_disabled(home: &Path) -> bool {
    home.join("desktop-safe-mode").is_file() || home.join("plugins-disabled").is_file()
}

pub(crate) fn desktop_folder_path(home: &Path) -> PathBuf {
    home.join("desktop-folder")
}

pub(crate) fn load_desktop_folder(home: &Path) -> Option<PathBuf> {
    let value = std::fs::read_to_string(desktop_folder_path(home)).ok()?;
    let path = PathBuf::from(value.trim());
    path.is_dir().then_some(path)
}

pub(crate) fn save_desktop_folder(home: &Path, folder: Option<&Path>) -> Result<(), String> {
    match folder {
        Some(path) => std::fs::write(desktop_folder_path(home), format!("{}\n", path.display()))
            .map_err(|error| error.to_string()),
        None => match std::fs::remove_file(desktop_folder_path(home)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        },
    }
}

pub(crate) fn last_good_path(home: &Path) -> PathBuf {
    home.join("desktop-last-good")
}

pub(crate) fn load_last_good(home: &Path) -> Option<String> {
    std::fs::read_to_string(last_good_path(home))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty() && value != "default")
}

pub(crate) fn save_last_good(home: &Path, profile: &str) {
    if profile != "default" {
        let _ = std::fs::write(last_good_path(home), format!("{profile}\n"));
    }
}

pub(crate) fn current_profile(home: &Path) -> String {
    std::fs::read_to_string(home.join("desktop-profile"))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "default".to_owned())
}

pub(crate) fn list_profiles(home: &Path) -> Vec<String> {
    let mut profiles = vec!["default".to_owned()];
    if let Ok(entries) = std::fs::read_dir(home.join("profiles")) {
        for entry in entries.flatten() {
            if entry.path().is_dir()
                && let Some(name) = entry.file_name().to_str()
                && !profiles.iter().any(|existing| existing == name)
            {
                profiles.push(name.to_owned());
            }
        }
    }
    profiles.sort();
    profiles
}

pub(crate) fn log_line(home: &Path, message: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.join("desktop.log"))
    {
        let _ = writeln!(file, "{} {message}", now_seconds());
    }
}

pub(crate) fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

pub(crate) fn free_port() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

pub(crate) fn wait_health(port: u16, timeout: Duration) -> std::io::Result<()> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_millis(250),
        )
        .is_ok()
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(std::io::Error::other(format!(
        "dshr serve did not start on port {port} within {timeout:?}"
    )))
}

pub(crate) fn find_binary() -> std::io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("DSHR_BIN") {
        return Ok(PathBuf::from(path));
    }
    if let Ok(current) = std::env::current_exe()
        && let Some(parent) = current.parent()
    {
        let sibling = parent.join(if cfg!(windows) { "dshr.exe" } else { "dshr" });
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(if cfg!(windows) { "dshr.exe" } else { "dshr" });
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(std::io::Error::other(
        "dshr binary not found; build `dshr-cli` or set DSHR_BIN",
    ))
}
