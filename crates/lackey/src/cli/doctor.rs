//! `lackey doctor`: whether lackey can run in a project. A row for each thing it needs
//! (`claude` for tasks, the model provider for questions and claims, Jev for triage, its
//! settings, the ledger and the records), each `ok`, `warn` or `FAIL` with what it found, and
//! last whether the editor's server needs the project trusted. It only reads.
//!
//! `warn` means lackey runs but does less than a newcomer expects: with no model provider no
//! question is answered, and with no Jev key only empty bodies are offered.

use std::io::Write;

use anyhow::Result;
use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
use sorcerer_core::adapters::trust_list::TrustList;
use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::trust::needs_trust;
use sorcerer_core::ports::env::Env;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_models::adapters::providers::default_provider_for;

use crate::adapters::claude_agent::{runner_found, runner_version_output};
use crate::adapters::jsonl_task_store::JsonlTaskStore;
use crate::adapters::state_files::StateFiles;
use crate::adapters::wiring::claude_settings;
use crate::domain::claude_version::{ClaudeVersion, MIN_CLAUDE_FOR_SUBAGENT_READS};
use crate::domain::config::{PRODUCT, lackey_config};
use crate::domain::log_text::usd;
use crate::ports::task_store::TaskStore;
pub use sorcerer_core::domain::doctor::Finding;

/// One row: what was checked, and what was found.
#[derive(Debug, Clone, PartialEq)]
pub struct DoctorRow {
    pub name: &'static str,
    pub finding: Finding,
}

/// Prints the rows. The exit code is 2 when any row failed, else 0: a `warn` row does not fail.
pub(super) fn doctor(project: &Project, env: &dyn Env, out: &mut dyn Write) -> Result<i32> {
    let rows = doctor_rows(project, env);
    for row in &rows {
        write!(out, "{}", row_text(row))?;
    }
    let failed = rows
        .iter()
        .any(|row| matches!(row.finding, Finding::Fail(_)));
    Ok(if failed { 2 } else { 0 })
}

/// The rows, in this order: `claude`, `provider`, `jev`, `config`, `ledger`, `records`,
/// `trust`.
pub fn doctor_rows(project: &Project, env: &dyn Env) -> Vec<DoctorRow> {
    let row = |name, finding: Finding| DoctorRow { name, finding };
    vec![
        row("claude", claude_row(project)),
        row("provider", provider_row(project, env)),
        row("jev", jev_row(env)),
        row("config", config_row(project).into()),
        row("ledger", ledger_row(project).into()),
        row("records", records_row(project).into()),
        row(
            "trust",
            Finding::Ok(trust_row(project, TrustList::user(env).as_ref())),
        ),
    ]
}

/// Tasks run on Claude Code headless: `claude` must be found, and should be new enough that
/// its hook input marks a subagent's call (`MIN_CLAUDE_FOR_SUBAGENT_READS`).
fn claude_row(project: &Project) -> Finding {
    let runner = claude_settings(project)
        .runner
        .unwrap_or_else(|| "claude".into());
    if !runner_found(&runner) {
        return Finding::Fail(format!(
            "{} is not found; tasks need Claude Code (https://claude.com/claude-code), questions and claims do not",
            runner.display()
        ));
    }
    let version = runner_version_output(&runner)
        .as_deref()
        .and_then(ClaudeVersion::of_version_output);
    claude_version_finding(&runner.display().to_string(), version)
}

/// The `claude` row for a runner found, by its version.
///
/// Example: `claude` at 2.1.332 is `ok claude 2.1.332 (tasks run on it, on your own login)`; at
/// 2.1.300 it warns that a subagent's reads cannot be told from the agent's.
fn claude_version_finding(runner: &str, version: Option<ClaudeVersion>) -> Finding {
    match version {
        Some(version) if version.tells_subagents_apart() => Finding::Ok(format!(
            "{runner} {version} (tasks run on it, on your own login)"
        )),
        Some(version) => Finding::Warn(format!(
            "{runner} {version} is older than {MIN_CLAUDE_FOR_SUBAGENT_READS}: lackey cannot tell a subagent's Read from the agent's, so a write may land over a file only a subagent read; update Claude Code (`claude update`)"
        )),
        None => Finding::Warn(format!(
            "{runner} (its version could not be read: lackey needs {MIN_CLAUDE_FOR_SUBAGENT_READS} or later to tell a subagent's Read from the agent's)"
        )),
    }
}

/// The provider questions and claims are answered on. A warning, not a failure, when there
/// is none: lackey still offers tasks.
fn provider_row(project: &Project, env: &dyn Env) -> Finding {
    match default_provider_for(project, env) {
        Ok((_, choice)) if choice.name == "claude" => {
            Finding::Ok("claude (questions and claims)".to_string())
        }
        Ok((_, choice)) => Finding::Ok(format!(
            "{} (questions and claims; tasks still need claude: no other agent exists yet)",
            choice.name
        )),
        Err(e) => Finding::Warn(format!(
            "none ({e}): questions and claims are not answered; install Claude Code and run `claude` once to log in"
        )),
    }
}

/// Jev classifies what you write. A warning, not a failure, without its key: nothing is
/// classified, and only empty bodies become offers.
fn jev_row(env: &dyn Env) -> Finding {
    match env.var("JEV_API_KEY") {
        Some(_) => Finding::Ok("JEV_API_KEY is set (triage on idle)".to_string()),
        None => Finding::Warn(
            "JEV_API_KEY is not set: nothing you write is classified, only empty bodies are offered; get a free key at https://typesafe.ai and export JEV_API_KEY in your shell profile".to_string(),
        ),
    }
}

fn config_row(project: &Project) -> Result<String, String> {
    let config = lackey_config(project).map_err(|e| e.to_string())?;
    Ok(format!(
        "model {}, {} a task, {} a day, {} a day of triage",
        config.model,
        usd(config.budget_per_task),
        usd(config.budget_per_day),
        usd(config.triage_per_day)
    ))
}

fn ledger_row(project: &Project) -> Result<String, String> {
    let ledger = JsonlLedger::at(project.state.join("ledger.jsonl"));
    let rows = ledger.read().map_err(|e| e.to_string())?;
    let ours = rows.errands.iter().filter(|e| e.product == PRODUCT).count();
    Ok(format!(
        "{} rows, {ours} of them lackey's",
        rows.errands.len()
    ))
}

fn records_row(project: &Project) -> Result<String, String> {
    let state = StateFiles::for_project(project).map_err(|e| e.to_string())?;
    let rows = JsonlTaskStore::at(state.tasks())
        .read()
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "{} tasks, {} lines skipped",
        rows.tasks.len(),
        rows.skipped
    ))
}

/// Whether the editor's server will run in the project. Never a failure.
fn trust_row(project: &Project, list: Option<&TrustList>) -> String {
    let reasons = needs_trust(project);
    if reasons.is_empty() {
        "not needed".to_string()
    } else if list.is_some_and(|list| list.is_trusted(&project.root)) {
        "trusted".to_string()
    } else {
        let keys: Vec<&str> = reasons.iter().map(|r| r.key.as_str()).collect();
        format!("not trusted: run `lackey trust` ({})", keys.join(", "))
    }
}

fn row_text(row: &DoctorRow) -> String {
    let name = row.name;
    match &row.finding {
        Finding::Ok(found) => format!("{name:<9} ok    {found}\n"),
        Finding::Warn(why) => format!("{name:<9} warn  {why}\n"),
        Finding::Fail(why) => format!("{name:<9} FAIL  {why}\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claude_too_old_to_mark_subagents_is_a_warning() {
        let at = |text: &str| ClaudeVersion::of_version_output(text);
        assert!(matches!(
            claude_version_finding("claude", at("2.1.332 (Claude Code)")),
            Finding::Ok(found) if found.starts_with("claude 2.1.332 (tasks run on it")
        ));
        assert!(matches!(
            claude_version_finding("claude", at("2.1.300 (Claude Code)")),
            Finding::Warn(why) if why.contains("older than 2.1.309")
        ));
        assert!(matches!(
            claude_version_finding("claude", None),
            Finding::Warn(_)
        ));
    }
}
