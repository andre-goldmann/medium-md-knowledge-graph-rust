//! One place for running an external CLI with a timeout: spawn, wait on a
//! thread, kill on timeout. The caller interprets the exit status and
//! output.

use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

pub fn run_with_timeout(
    mut command: Command,
    timeout: Duration,
    name: &str,
) -> Result<Output, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                format!("the {name} CLI was not found; this part of the live look did not succeed")
            }
            _ => format!("{name} could not be started: {err}"),
        })?;
    let id = child.id();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let output = match rx.recv_timeout(timeout) {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => return Err(format!("{name} could not be read: {err}")),
        Err(_) => {
            let _ = Command::new("kill").args(["-9", &id.to_string()]).status();
            let _ = rx.recv_timeout(Duration::from_secs(2));
            return Err(format!(
                "{name} did not answer within {} seconds; this part of the live look did not succeed",
                timeout.as_secs()
            ));
        }
    };
    Ok(output)
}
