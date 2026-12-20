use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Utc};

pub(crate) struct Paths {
    pub state: PathBuf,
    pub secret: PathBuf,
    pub secret_two: PathBuf,
    pub last_success: PathBuf,
    pub last_success_two: PathBuf,
    pub lock: PathBuf,
    pub logs: PathBuf,
    pub library: PathBuf,
    pub profile: PathBuf,
    pub mail_fixture: Option<PathBuf>,
    pub mail_fixture_two: Option<PathBuf>,
}

pub(crate) struct Secret {
    pub address: String,
    pub app_password: String,
}

impl Paths {
    pub fn from_env() -> Self {
        let state = std::env::var_os("MARKDOWNER_STATE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/mnt/c/Users/andre/.medium-md"));
        let library = std::env::var_os("MARKDOWNER_LIBRARY")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/mnt/c/Users/andre/workspace/medium"));
        let profile = std::env::var_os("MARKDOWNER_PROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/home/soulsaver/.medium-md/chrome-profile"));
        Self {
            secret: state.join("gmail.env"),
            secret_two: state.join("gmail-2.env"),
            last_success: state.join("last-success"),
            last_success_two: state.join("last-success-2"),
            lock: state.join("markdowner.lock"),
            logs: state.join("logs"),
            state,
            library,
            profile,
            mail_fixture: std::env::var_os("MARKDOWNER_MAIL_FIXTURE").map(PathBuf::from),
            mail_fixture_two: std::env::var_os("MARKDOWNER_MAIL_FIXTURE_2").map(PathBuf::from),
        }
    }
}

pub(crate) struct RunLog {
    file: fs::File,
    interactive: bool,
}

impl RunLog {
    pub fn create(dir: &Path, started: DateTime<Local>, interactive: bool) -> Result<Self, String> {
        fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        let name = started.format("%Y-%m-%dT%H%M%S.log").to_string();
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(name))
            .map_err(|err| err.to_string())?;
        Ok(Self { file, interactive })
    }

    pub fn line(&mut self, line: &str) -> Result<(), String> {
        writeln!(self.file, "{line}").map_err(|err| err.to_string())?;
        if self.interactive {
            println!("{line}");
        }
        Ok(())
    }
}

pub(crate) struct Lock {
    path: PathBuf,
}

impl Lock {
    pub fn acquire(path: &Path) -> Result<Self, String> {
        if path.exists() {
            let pid = fs::read_to_string(path).unwrap_or_default();
            let pid = pid.trim();
            if !pid.is_empty() && Path::new(&format!("/proc/{pid}")).exists() {
                return Err("A run is already in progress.".into());
            }
        }
        fs::write(path, std::process::id().to_string()).map_err(|err| err.to_string())?;
        Ok(Self {
            path: path.to_path_buf(),
        })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(crate) fn read_secret(path: &Path) -> Result<Secret, String> {
    let text = fs::read_to_string(path).map_err(|_| {
        format!(
            "Gmail secret file is missing at '{}'. Nothing new was written.",
            path.display()
        )
    })?;
    let mut address = None;
    let mut app_password = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("GMAIL_ADDRESS=") {
            address = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("GMAIL_APP_PASSWORD=") {
            app_password = Some(value.trim().replace(' ', ""));
        }
    }
    match (address, app_password) {
        (Some(address), Some(app_password)) if !address.is_empty() && !app_password.is_empty() => {
            Ok(Secret {
                address,
                app_password,
            })
        }
        _ => Err("Gmail secret file is incomplete. Nothing new was written.".into()),
    }
}

pub(crate) fn read_since(path: &Path) -> Result<DateTime<Utc>, String> {
    if !path.exists() {
        return Ok(super::first_day());
    }
    read_watermark(path)
}

pub(crate) fn read_since_two(path: &Path) -> Result<Option<DateTime<Utc>>, String> {
    if !path.exists() {
        return Ok(None);
    }
    read_watermark(path).map(Some)
}

fn read_watermark(path: &Path) -> Result<DateTime<Utc>, String> {
    let text = fs::read_to_string(path)
        .map_err(|_| "last-success is unreadable. Nothing new was written.".to_string())?;
    DateTime::parse_from_rfc3339(text.trim())
        .map(|stamp| stamp.with_timezone(&Utc))
        .map_err(|_| "last-success is unreadable. Nothing new was written.".to_string())
}

pub(crate) fn write_last_success(path: &Path, started: DateTime<Local>) -> Result<(), String> {
    fs::write(path, started.with_timezone(&Utc).to_rfc3339()).map_err(|err| err.to_string())
}

pub fn last_admitted_path(state_dir: &Path) -> PathBuf {
    state_dir.join("last-admitted.json")
}

pub fn write_last_admitted(state_dir: &Path, names: &[String]) -> Result<(), String> {
    fs::create_dir_all(state_dir).map_err(|err| err.to_string())?;
    let payload = serde_json::json!({ "paths": names });
    fs::write(
        last_admitted_path(state_dir),
        serde_json::to_string_pretty(&payload).map_err(|err| err.to_string())? + "\n",
    )
    .map_err(|err| err.to_string())
}

pub fn read_last_admitted(state_dir: &Path) -> Result<Vec<String>, String> {
    let path = last_admitted_path(state_dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|err| err.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|err| err.to_string())?;
    Ok(value
        .get("paths")
        .and_then(|paths| paths.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}
