//! One place for running an external CLI with a timeout: spawn, wait on a
//! thread, kill on timeout. The caller interprets the exit status and
//! output, and turns [`ProcessError`] into its own message.

use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[derive(Debug)]
pub enum ProcessError {
    /// The CLI binary was not found.
    NotFound,
    /// The CLI did not answer before the timeout ran out.
    Timeout { name: String, seconds: u64 },
    /// Spawning or reading the CLI failed.
    Io(String),
}

pub fn run_with_timeout(
    mut command: Command,
    timeout: Duration,
    name: &str,
) -> Result<Output, ProcessError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command.spawn().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => ProcessError::NotFound,
        _ => ProcessError::Io(format!("{name} could not be started: {err}")),
    })?;
    let id = child.id();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let output = match rx.recv_timeout(timeout) {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => return Err(ProcessError::Io(format!("{name} could not be read: {err}"))),
        Err(_) => {
            let _ = Command::new("kill").args(["-9", &id.to_string()]).status();
            let _ = rx.recv_timeout(Duration::from_secs(2));
            return Err(ProcessError::Timeout {
                name: name.to_string(),
                seconds: timeout.as_secs(),
            });
        }
    };
    Ok(output)
}

impl ProcessError {
    /// `not_found` is the message when the CLI binary is missing.
    /// `timeout_suffix` is appended after the seconds (empty, or a leading
    /// separator plus the caller's consequence).
    pub fn into_message(self, not_found: &str, timeout_suffix: &str) -> String {
        match self {
            ProcessError::NotFound => not_found.to_string(),
            ProcessError::Timeout { name, seconds } => {
                format!("{name} did not answer within {seconds} seconds{timeout_suffix}")
            }
            ProcessError::Io(reason) => reason,
        }
    }
}

/// The stderr (or stdout when stderr is empty), trimmed and capped.
pub fn trimmed_detail(output: &Output, cap: usize) -> String {
    let detail = String::from_utf8_lossy(if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    });
    let detail = detail.trim();
    if detail.chars().count() > cap {
        detail.chars().take(cap).collect::<String>()
    } else {
        detail.to_string()
    }
}
