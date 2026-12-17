//! The Agents an ideas run can ask. Article text goes out in a prompt file, never on the command line.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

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
        if !session_id.is_empty() {
            let _ = Command::new("agent")
                .args(["sessions", "delete", session_id])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    Ok(reply)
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
    mut command: Command,
    timeout: Duration,
    name: &str,
    missing: &str,
    signed_out: &str,
) -> Result<CommandOutput, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(missing.to_string());
        }
        Err(err) => return Err(err.to_string()),
    };
    let id = child.id();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let output = match rx.recv_timeout(timeout) {
        Ok(Ok(output)) => output,
        Ok(Err(err)) => return Err(err.to_string()),
        Err(_) => {
            let _ = Command::new("kill").args(["-9", &id.to_string()]).status();
            let _ = rx.recv_timeout(Duration::from_secs(2));
            let label = if name == "pi" { "pi" } else { "Grok" };
            return Err(format!(
                "{label} did not answer within {} seconds; nothing was written.",
                timeout.as_secs()
            ));
        }
    };
    if !output.status.success() {
        let detail = String::from_utf8_lossy(if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        });
        let detail = detail.trim();
        let detail = if detail.chars().count() > 500 {
            detail.chars().take(500).collect::<String>()
        } else {
            detail.to_string()
        };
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

