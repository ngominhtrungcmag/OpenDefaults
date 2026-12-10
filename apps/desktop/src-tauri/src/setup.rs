//! Runs the macbook-dev-setup installer and streams its output to the UI.
//! Arguments are whitelisted; the installer is never run with sudo and has no stdin.
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State, Window};

const MODES: &[&str] = &[
    "full", "minimal", "dotnet", "frontend", "mobile", "devops", "python", "ai", "everyday",
    "custom",
];
const PROFILES: &[&str] = &[
    "dotnet",
    "frontend",
    "mobile",
    "devops",
    "python",
    "apps",
    "terminal",
    "ide",
    "ai-codex",
    "ai-claude",
    "ai-google",
    "ai-desktop",
];
const BREW_BINS: &[&str] = &[
    "/opt/homebrew/bin/macbook-dev-setup",
    "/usr/local/bin/macbook-dev-setup",
];

#[derive(Default)]
pub struct SetupState(Arc<Mutex<Option<Child>>>);

#[derive(Debug, Serialize)]
pub struct SetupError {
    code: &'static str,
    message: String,
}

fn err(code: &'static str, message: impl Into<String>) -> SetupError {
    SetupError {
        code,
        message: message.into(),
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn run_setup(
    window: Window,
    app: AppHandle,
    state: State<'_, SetupState>,
    dir: Option<String>,
    mode: String,
    profiles: Vec<String>,
    ai: Option<String>,
    dry_run: bool,
) -> Result<(), SetupError> {
    if window.label() != "main" {
        return Err(err(
            "forbidden",
            "This command is only available to the main window",
        ));
    }
    if !MODES.contains(&mode.as_str()) {
        return Err(err("invalid_input", "Unknown setup mode"));
    }
    if profiles.iter().any(|p| !PROFILES.contains(&p.as_str())) {
        return Err(err("invalid_input", "Unknown package profile"));
    }
    if mode == "custom" && profiles.is_empty() {
        return Err(err("invalid_input", "Choose at least one package profile"));
    }

    let (program, mut args): (String, Vec<String>) =
        match dir.filter(|d| !d.is_empty()) {
            Some(dir) => {
                let script = PathBuf::from(dir).join("install.sh");
                if !script.is_file() {
                    return Err(err(
                        "not_found",
                        "install.sh was not found in the chosen folder",
                    ));
                }
                (
                    "/bin/bash".into(),
                    vec![script.to_string_lossy().into_owned()],
                )
            }
            None => match BREW_BINS.iter().find(|p| PathBuf::from(p).is_file()) {
                Some(bin) => ((*bin).into(), vec![]),
                None => return Err(err(
                    "not_found",
                    "macbook-dev-setup is not installed. Choose a downloaded repository folder.",
                )),
            },
        };
    if dry_run {
        args.push("--dry-run".into());
    }
    args.extend(["--mode".into(), mode.clone()]);
    match ai.as_deref() {
        Some("with") => args.push("--with-ai".into()),
        Some("skip") => args.push("--skip-ai".into()),
        _ => {}
    }
    if mode == "custom" {
        args.extend(profiles);
    }

    let mut slot = state
        .0
        .lock()
        .map_err(|_| err("platform_error", "Setup state is unavailable"))?;
    if slot.is_some() {
        return Err(err("busy", "A setup run is already in progress"));
    }
    // sh merges stderr into stdout so one reader sees ordered output.
    let path = format!(
        "/opt/homebrew/bin:/usr/local/bin:{}",
        std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".into())
    );
    let mut child = Command::new("/bin/sh")
        .args(["-c", "exec \"$0\" \"$@\" 2>&1", &program])
        .args(&args)
        .env("PATH", path)
        .env("NONINTERACTIVE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| {
            err(
                "platform_error",
                format!("Could not start the installer: {e}"),
            )
        })?;
    let stdout = child.stdout.take();
    *slot = Some(child);
    drop(slot);

    let shared = Arc::clone(&state.0);
    std::thread::spawn(move || {
        if let Some(out) = stdout {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = app.emit("setup-log", line);
            }
        }
        let code = shared
            .lock()
            .ok()
            .and_then(|mut s| s.take())
            .and_then(|mut c| c.wait().ok())
            .and_then(|s| s.code())
            .unwrap_or(-1);
        let _ = app.emit("setup-done", code);
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_setup(window: Window, state: State<'_, SetupState>) -> Result<(), SetupError> {
    if window.label() != "main" {
        return Err(err(
            "forbidden",
            "This command is only available to the main window",
        ));
    }
    if let Some(child) = state
        .0
        .lock()
        .map_err(|_| err("platform_error", "Setup state is unavailable"))?
        .as_mut()
    {
        let _ = child.kill(); // shortcut: kills only the top process, not brew children; upgrade with a process group kill.
    }
    Ok(())
}
