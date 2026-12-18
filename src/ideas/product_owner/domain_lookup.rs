//! Probing whether a domain of the Idea's name is already in use, through
//! the `host` CLI: a domain that resolves at an address is taken, an
//! NXDOMAIN is a miss, and an unreachable resolver is a failure of the
//! probe.

use std::process::Command;
use std::time::Duration;

use crate::ideas::process::{run_with_timeout, ProcessError};

/// The endings the look probes; any one that resolves counts.
const DOMAIN_ENDINGS: [&str; 10] = [
    "com", "io", "ai", "dev", "app", "net", "org", "co", "de", "tech",
];

const HOST_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomainProbeOutcome {
    pub taken: Vec<String>,
    pub probe_notes: Vec<String>,
}

pub trait DomainLookup {
    /// The resolving domains of `name_slug` among the probed endings.
    fn probe(&self, name_slug: &str) -> Result<DomainProbeOutcome, String>;
}

pub struct HostLookup;

impl DomainLookup for HostLookup {
    fn probe(&self, name_slug: &str) -> Result<DomainProbeOutcome, String> {
        let mut taken = Vec::new();
        let mut probe_notes = Vec::new();
        for ending in DOMAIN_ENDINGS {
            let domain = format!("{name_slug}.{ending}");
            match host_status(&domain) {
                Ok(HostOutcome::Taken) => taken.push(domain),
                Ok(HostOutcome::Miss) | Ok(HostOutcome::Error) => {}
                Err(reason) => probe_notes.push(format!("{domain}: {reason}")),
            }
        }
        if taken.is_empty() && probe_notes.len() == DOMAIN_ENDINGS.len() {
            return Err(
                "the host CLI could not reach a resolver; domains were not checked".to_string(),
            );
        }
        Ok(DomainProbeOutcome { taken, probe_notes })
    }
}

fn host_status(domain: &str) -> Result<HostOutcome, String> {
    let mut command = Command::new("host");
    command.args(["-W", "2", domain]);
    let output = run_with_timeout(command, HOST_WAIT, "host").map_err(host_error)?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let outcome = classify_host_output(&text, output.status.success());
    match outcome {
        HostOutcome::Error => Err(
            resolver_failure_detail(&text)
                .unwrap_or_else(|| "host returned no answer".to_string()),
        ),
        other => Ok(other),
    }
}

fn resolver_failure_detail(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if lower.contains("servfail")
        || lower.contains("timed out")
        || lower.contains("no servers could be reached")
        || lower.contains("connection refused")
    {
        Some(text.trim().to_string())
    } else {
        None
    }
}

fn host_error(error: ProcessError) -> String {
    match error {
        ProcessError::NotFound => {
            "the host CLI was not found; domains were not checked".to_string()
        }
        ProcessError::Timeout { name, seconds } => {
            format!("{name} did not answer within {seconds} seconds")
        }
        ProcessError::Io(reason) => reason,
    }
}

#[derive(Debug, PartialEq)]
pub enum HostOutcome {
    Taken,
    Miss,
    Error,
}

fn classify_host_output(text: &str, success: bool) -> HostOutcome {
    if text.contains("has address") || text.contains("has IPv6 address") {
        return HostOutcome::Taken;
    }
    if text.contains("NXDOMAIN") {
        return HostOutcome::Miss;
    }
    if !success && text.trim().is_empty() {
        return HostOutcome::Error;
    }
    if resolver_failure_detail(text).is_some() {
        return HostOutcome::Error;
    }
    if !success {
        return HostOutcome::Error;
    }
    HostOutcome::Miss
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolving_domain_is_taken_and_nxdomain_is_a_miss() {
        assert_eq!(
            classify_host_output("github.com has address 140.82.121.3", true),
            HostOutcome::Taken
        );
        assert_eq!(
            classify_host_output("github.com has IPv6 address ::1", true),
            HostOutcome::Taken
        );
        assert_eq!(
            classify_host_output(
                "Host no-such-domain-xyz123.com not found: 3(NXDOMAIN)",
                false
            ),
            HostOutcome::Miss
        );
        assert_eq!(classify_host_output("", false), HostOutcome::Error);
        assert_eq!(
            classify_host_output(
                "Host foo.com not found: 2(SERVFAIL)",
                false
            ),
            HostOutcome::Error
        );
        assert_eq!(
            classify_host_output(";; connection timed out; no servers could be reached", false),
            HostOutcome::Error
        );
        // A domain with records but no address is not a website: a miss.
        assert_eq!(
            classify_host_output("github.com mail is handled by 0 x.com.", true),
            HostOutcome::Miss
        );
    }

    #[test]
    #[ignore = "runs the real host CLI"]
    fn the_real_host_lookup_classifies_domains() {
        assert_eq!(host_status("github.com").unwrap(), HostOutcome::Taken);
        assert_eq!(
            host_status("this-domain-surely-does-not-exist-xyz123.com").unwrap(),
            HostOutcome::Miss
        );
    }
}
