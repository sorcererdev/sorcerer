//! Which Claude Code a task runs on, as far as lackey depends on it: a `Read` made by a
//! subagent must not count as the agent's (`FileRead::of_hook_input`), and only a claude whose
//! hook input marks a subagent's call (`agent_id`) lets lackey tell them apart.

use std::fmt;

/// A Claude Code release: `2.1.332`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClaudeVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

/// The oldest claude whose hook input is known to mark a subagent's call with `agent_id`: the
/// oldest release whose bundled hook schema was read for it (2.1.309, 2.1.325, 2.1.331 and
/// 2.1.332 all say "Present only when the hook fires from within a subagent").
pub const MIN_CLAUDE_FOR_SUBAGENT_READS: ClaudeVersion = ClaudeVersion {
    major: 2,
    minor: 1,
    patch: 309,
};

impl ClaudeVersion {
    /// The version `claude --version` prints first; `None` when it prints none.
    ///
    /// Example: `2.1.332 (Claude Code)` is 2.1.332.
    pub fn of_version_output(output: &str) -> Option<ClaudeVersion> {
        let word = output.split_whitespace().next()?;
        let mut numbers = word.split('.').map(|number| number.parse::<u32>().ok());
        let version = ClaudeVersion {
            major: numbers.next()??,
            minor: numbers.next()??,
            patch: numbers.next()??,
        };
        numbers.next().is_none().then_some(version)
    }

    /// Whether its hook input marks a subagent's call, as far as is known.
    pub fn tells_subagents_apart(self) -> bool {
        self >= MIN_CLAUDE_FOR_SUBAGENT_READS
    }
}

impl fmt::Display for ClaudeVersion {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_from_claudes_own_words() {
        let version = ClaudeVersion::of_version_output("2.1.332 (Claude Code)\n").unwrap();
        assert_eq!(version.to_string(), "2.1.332");
        assert!(version.tells_subagents_apart());
        let old = ClaudeVersion::of_version_output("2.1.300 (Claude Code)").unwrap();
        assert!(!old.tells_subagents_apart());
        assert_eq!(ClaudeVersion::of_version_output("claude"), None);
        assert_eq!(ClaudeVersion::of_version_output("2.1"), None);
    }
}
