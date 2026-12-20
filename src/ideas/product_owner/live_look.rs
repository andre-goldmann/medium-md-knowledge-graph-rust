//! The live look: the evidence the program gathers for one pass. One part
//! either succeeded — listing what it found, what it recorded as not found,
//! and notes naming what it could not check — or it did not succeed,
//! carrying the reason the standing names.

use serde_json::{json, Value};

use crate::ideas::client::ModelClient;

use super::report::ReportIdea;

/// Context the live look needs beyond the Idea and the GitHub owner.
pub struct GatherContext<'a> {
    pub agent: &'a str,
    pub client: &'a mut dyn ModelClient,
}

pub const OWN_REPOSITORIES: &str = "own_repositories";
pub const PUBLIC_PROJECTS: &str = "public_projects";
pub const TAKEN_NAMES: &str = "taken_names";
pub const COVERED_PREMISES: &str = "covered_premises";

#[derive(Clone, Debug, PartialEq)]
pub enum LookPart {
    Succeeded {
        found: Vec<String>,
        not_found: Vec<String>,
        /// What the part could not check although it succeeded — for example
        /// that private own repositories were not checked.
        notes: Vec<String>,
    },
    NotSucceeded {
        reason: String,
    },
}

impl LookPart {
    pub fn not_succeeded(reason: &str) -> Self {
        Self::NotSucceeded {
            reason: reason.to_string(),
        }
    }

    pub fn to_payload(&self) -> Value {
        match self {
            LookPart::Succeeded {
                found,
                not_found,
                notes,
            } => json!({
                "status": "succeeded",
                "found": found,
                "not_found": not_found,
                "notes": notes,
            }),
            LookPart::NotSucceeded { reason } => json!({
                "status": "not succeeded",
                "reason": reason,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveLookOutcome {
    pub own_repositories: LookPart,
    pub public_projects: LookPart,
    pub taken_names: LookPart,
    pub covered_premises: LookPart,
}

impl LiveLookOutcome {
    pub fn all_not_succeeded(reason: &str) -> Self {
        Self {
            own_repositories: LookPart::not_succeeded(reason),
            public_projects: LookPart::not_succeeded(reason),
            taken_names: LookPart::not_succeeded(reason),
            covered_premises: LookPart::not_succeeded(reason),
        }
    }

    pub fn parts(&self) -> [(&'static str, &LookPart); 4] {
        [
            (OWN_REPOSITORIES, &self.own_repositories),
            (PUBLIC_PROJECTS, &self.public_projects),
            (TAKEN_NAMES, &self.taken_names),
            (COVERED_PREMISES, &self.covered_premises),
        ]
    }

    pub fn to_payload(&self) -> Value {
        let mut map = serde_json::Map::new();
        for (name, part) in self.parts() {
            map.insert(name.to_string(), part.to_payload());
        }
        Value::Object(map)
    }

    /// The parts that did not succeed, named for the standing.
    pub fn not_succeeded_parts(&self) -> Vec<&'static str> {
        self.parts()
            .into_iter()
            .filter(|(_, part)| matches!(part, LookPart::NotSucceeded { .. }))
            .map(|(name, _)| name)
            .collect()
    }
}

/// One part's human-readable name, for messages a person reads; the JSON
/// keys stay machine-shaped.
pub fn label(name: &str) -> &str {
    match name {
        OWN_REPOSITORIES => "own repositories",
        PUBLIC_PROJECTS => "public projects",
        TAKEN_NAMES => "taken names",
        COVERED_PREMISES => "covered premises",
        other => other,
    }
}

/// The live look one pass gathers for one Idea. The owner is the GitHub
/// owner named for the pass; the pass resolves its default before this.
pub trait LiveLook: Send {
    fn gather(
        &mut self,
        idea: &ReportIdea,
        owner: &str,
        context: GatherContext<'_>,
    ) -> LiveLookOutcome;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_not_succeeded_part_carries_its_reason_and_a_succeeded_part_its_finds() {
        let outcome = LiveLookOutcome {
            own_repositories: LookPart::Succeeded {
                found: vec!["knowledge".to_string()],
                not_found: vec!["taken-name: not found".to_string()],
                notes: vec!["private own repositories were not checked".to_string()],
            },
            public_projects: LookPart::not_succeeded("gh was missing"),
            taken_names: LookPart::not_succeeded("gh was missing"),
            covered_premises: LookPart::not_succeeded("gh was missing"),
        };
        let payload = outcome.to_payload();
        let text = payload.to_string();
        assert!(text.contains("\"own_repositories\""));
        assert!(text.contains("\"status\":\"succeeded\""));
        assert!(text.contains("\"status\":\"not succeeded\""));
        assert!(text.contains("gh was missing"));
        assert!(text.contains("\"notes\":[\"private own repositories were not checked\"]"));
        assert_eq!(
            outcome.not_succeeded_parts(),
            vec!["public_projects", "taken_names", "covered_premises"]
        );
        assert_eq!(label(OWN_REPOSITORIES), "own repositories");
        assert_eq!(label("odd"), "odd");
    }
}
