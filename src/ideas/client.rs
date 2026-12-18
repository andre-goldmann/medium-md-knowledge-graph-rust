//! The Agents an ideas run can ask. Article text goes out in a prompt file, never on the command line.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::ideas::process::{run_with_timeout, trimmed_detail, ProcessError};
use crate::settings::Settings;

pub trait ModelClient {
    fn complete(&mut self, agent: &str, system: &str, user: &str) -> Result<String, String>;
}

pub fn validate_agent(agent: &str) -> Result<String, String> {
    validate_agent_for("ideas run", "No Ideas were written.", agent)
}

pub fn validate_agent_for(context: &str, consequence: &str, agent: &str) -> Result<String, String> {
    let agent = agent.trim().to_lowercase();
    if agent.is_empty() {
        return Err(format!(
            "The {context} needs an Agent: pass --agent with an accepted value ({}). {consequence}",
            accepted_agents()
        ));
    }
    if agent != "zai" && agent != "grok" {
        return Err(format!(
            "Unknown Agent '{agent}': accepted values are {}. {consequence}",
            accepted_agents()
        ));
    }
    Ok(agent)
}

pub fn agent_label(agent: &str) -> &str {
    match agent {
        "zai" => "z.ai",
        _ => "Grok",
    }
}

fn accepted_agents() -> &'static str {
    "grok, zai"
}

pub struct LiveClient {
    zai_model: String,
    timeout: Duration,
}

impl LiveClient {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            zai_model: settings.ideas.zai_model.clone(),
            timeout: Duration::from_secs(settings.ideas.request_timeout_seconds),
        }
    }
}

impl ModelClient for LiveClient {
    fn complete(&mut self, agent: &str, system: &str, user: &str) -> Result<String, String> {
        if agent == "zai" {
            complete_pi(&self.zai_model, system, user, self.timeout)
        } else {
            complete_grok(system, user, self.timeout)
        }
    }
}

fn complete_pi(model: &str, system: &str, user: &str, timeout: Duration) -> Result<String, String> {
    let path = temp_prompt("ideas-prompt-", ".json", user)?;
    let command = Command::new("pi");
    let mut command = command;
    command.args([
        "--print",
        "--mode",
        "text",
        "--model",
        model,
        "--thinking",
        "off",
        "--no-tools",
        "--no-mcp",
        "--no-session",
        "--no-context-files",
        "--no-extensions",
        "--no-skills",
        "--no-prompt-templates",
        "--system-prompt",
        system,
        "--",
    ]);
    command.arg(format!("@{}", path.display()));
    let result = run_command(
        command,
        timeout,
        "pi",
        "The pi CLI was not found; nothing was written. Install pi and sign in with 'pi auth login'.",
        "If pi is signed out, run 'pi auth login'.",
    );
    let _ = fs::remove_file(&path);
    let output = result?;
    if output.stdout.trim().is_empty() {
        return Err("pi returned an empty completion; nothing was written.".into());
    }
    Ok(output.stdout)
}

fn complete_grok(system: &str, user: &str, timeout: Duration) -> Result<String, String> {
    let scratch = std::env::temp_dir().join(format!(
        "ideas-grok-cwd-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&scratch)
        .map_err(|err| format!("failed to create '{}': {err}", scratch.display()))?;
    let prompt_path = scratch.join("ideas-prompt.txt");
    fs::write(&prompt_path, user)
        .map_err(|err| format!("failed to write '{}': {err}", prompt_path.display()))?;
    let mut command = Command::new("agent");
    command.args([
        "--output-format",
        "json",
        "--tools",
        "",
        "--disable-web-search",
        "--no-memory",
        "--cwd",
    ]);
    command.arg(&scratch);
    command.args(["--system-prompt", system, "--prompt-file"]);
    command.arg(&prompt_path);
    let result = run_command(
        command,
        timeout,
        "Grok",
        "The agent CLI was not found; nothing was written. Install the Grok CLI and sign in with 'agent login'.",
        "If Grok is signed out, run 'agent login'.",
    );
    let _ = fs::remove_dir_all(&scratch);
    let output = result?;
    let payload: serde_json::Value = serde_json::from_str(&output.stdout).map_err(|_| {
        "Grok returned an unusable completion; nothing was written.".to_string()
    })?;
    let reply = payload
        .get("text")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "Grok returned an unusable completion; nothing was written.".to_string())?
        .to_string();
    if let Some(session_id) = payload.get("sessionId").and_then(|value| value.as_str()) {
        forget_grok_session(session_id);
    }
    Ok(reply)
}

/// Deletes the session the Grok CLI opened for one request, so a
/// one-shot completion leaves nothing behind. Both the ideas run and the
/// live look's web searches use it.
pub(crate) fn forget_grok_session(session_id: &str) {
    if session_id.is_empty() {
        return;
    }
    let _ = Command::new("agent")
        .args(["sessions", "delete", session_id])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

struct CommandOutput {
    stdout: String,
}

fn temp_prompt(prefix: &str, suffix: &str, body: &str) -> Result<std::path::PathBuf, String> {
    let path = std::env::temp_dir().join(format!(
        "{prefix}{}-{}{suffix}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    let mut file = fs::File::create(&path)
        .map_err(|err| format!("failed to write '{}': {err}", path.display()))?;
    file.write_all(body.as_bytes())
        .map_err(|err| format!("failed to write '{}': {err}", path.display()))?;
    Ok(path)
}

fn run_command(
    command: Command,
    timeout: Duration,
    name: &str,
    missing: &str,
    signed_out: &str,
) -> Result<CommandOutput, String> {
    let output = run_with_timeout(command, timeout, name).map_err(|err| match err {
        ProcessError::NotFound => missing.to_string(),
        ProcessError::Timeout { name, seconds } => format!(
            "{name} did not answer within {seconds} seconds; nothing was written."
        ),
        ProcessError::Io(reason) => reason,
    })?;
    if !output.status.success() {
        let detail = trimmed_detail(&output, 500);
        let code = output.status.code().unwrap_or(1);
        let mut message = format!("{name} exited with code {code} before completing; nothing was written.");
        if name == "Grok" {
            message = format!("Grok exited with code {code} before completing; nothing was written.");
        }
        if !detail.is_empty() {
            message.push_str(&format!(" The CLI said: {detail}"));
        }
        message.push(' ');
        message.push_str(signed_out);
        return Err(message);
    }
    Ok(CommandOutput {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
    })
}

