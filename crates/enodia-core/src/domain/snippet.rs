use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: Uuid,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Snippet {
    pub fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty() || self.title.len() > 200 {
            return Err(Error::invalid("Enter a snippet title."));
        }
        if self.body.is_empty() || self.body.len() > 100_000 {
            return Err(Error::invalid("Enter a snippet body (up to 100 kB)."));
        }
        Ok(())
    }

    /// Why running this snippet needs an explicit review, if it does.
    ///
    /// This is a heuristic to slow users down, not a security boundary.
    pub fn review_reasons(body: &str) -> Vec<&'static str> {
        const DANGEROUS: &[&str] = &[
            "rm -r",
            "rm -f",
            "mkfs",
            "dd if=",
            "dd of=",
            "shutdown",
            "reboot",
            "poweroff",
            "> /dev/",
            ":(){",
            "chmod -r",
            "chown -r",
            "drop table",
            "drop database",
            "truncate ",
            "git push --force",
            "git push -f",
            "iptables -f",
            "userdel",
            "kill -9",
            "| sh",
            "| bash",
            "|sh",
            "|bash",
        ];
        let mut reasons = Vec::new();
        if body.trim_end_matches(['\r', '\n']).contains(['\r', '\n']) {
            reasons.push("multiline");
        }
        let lower = body.to_lowercase();
        if DANGEROUS.iter().any(|needle| lower.contains(needle)) {
            reasons.push("potentially_destructive");
        }
        if body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            reasons.push("control_characters");
        }
        reasons
    }
}

#[cfg(test)]
mod tests {
    use super::Snippet;

    #[test]
    fn review() {
        assert!(Snippet::review_reasons("uptime\n").is_empty());
        assert_eq!(Snippet::review_reasons("a\nb"), ["multiline"]);
        assert_eq!(
            Snippet::review_reasons("sudo RM -rf /x"),
            ["potentially_destructive"]
        );
        assert_eq!(Snippet::review_reasons("a\x1b[2J"), ["control_characters"]);
    }
}
