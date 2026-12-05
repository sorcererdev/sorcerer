//! `spellbook trust`: puts the project on the user's trust list, so the editor's server runs
//! spellbook in it although its config sets something that runs code or moves the API key,
//! and runs its sequences' checks as they are now; `--revoke` takes it off. The command line
//! itself never asks: typing `spellbook` in a project is the consent. The list is the one
//! `scry trust` writes, so a person with only spellbook installed can trust a project.

use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};
use regex::Regex;
use sorcerer_core::adapters::platform::dirs::NO_CONFIG_DIR;
use sorcerer_core::adapters::trust_list::TrustList;
use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::trust::{TrustReason, needs_trust};
use sorcerer_core::ports::env::Env;

use crate::adapters::sequence_dir::{
    CheckToTrust, TestSettingToTrust, sequence_trust_reasons, test_setting_trust_reasons,
    trust_checks,
};

/// Trusts the project's root (always, also when nothing needs trust today) with its check
/// commands as they are now, and prints what in its config needed it (a sequence's checks among
/// them: the editor runs them only while they are the ones trusted); with `revoke`, takes the
/// root off the list.
pub(super) fn trust(
    project: &Project,
    env: &dyn Env,
    revoke: bool,
    out: &mut dyn Write,
) -> Result<i32> {
    let list = TrustList::user(env)
        .with_context(|| format!("there is no place for the trust list: {NO_CONFIG_DIR}"))?;
    let root = &project.root;
    if revoke {
        let was_there = list.revoke(root)?;
        write!(out, "{}", revoked_text(root, was_there))?;
    } else {
        trust_checks(&list, project)?;
        let settings = needs_trust(project);
        let checks = sequence_trust_reasons(root);
        let tests = test_setting_trust_reasons(project);
        write!(out, "{}", trusted_text(root, &settings, &checks, &tests))?;
    }
    Ok(0)
}

// The command's text.

/// `trusted: <root>`, then the settings that run code and the checks the editor may now run,
/// or a line saying nothing needs trust.
fn trusted_text(
    root: &Path,
    settings: &[TrustReason],
    checks: &[CheckToTrust],
    tests: &[TestSettingToTrust],
) -> String {
    let details = if settings.is_empty() && checks.is_empty() && tests.is_empty() {
        "(nothing in its config needs trust today)\n".to_string()
    } else {
        settings_text(settings) + &checks_text(checks) + &test_commands_text(tests)
    };
    format!("trusted: {}\n{details}", root.display())
}

/// Each setting as `key = value`, under a heading; nothing when there are none.
fn settings_text(settings: &[TrustReason]) -> String {
    if settings.is_empty() {
        return String::new();
    }
    let lines: String = settings
        .iter()
        .map(|setting| format!("  {} = {}\n", setting.key, setting.value))
        .collect();
    format!("settings that run code:\n{lines}")
}

/// The checks grouped by sequence file, one line per step: its number, its name when it has
/// one, and its command with each template part written `<name>`. Nothing when there are none.
///
/// Example: step 2, "Persistence", running `make test-{= root_feature =}`, prints as
/// `step 2 (Persistence)  make test-<root_feature>`.
fn checks_text(checks: &[CheckToTrust]) -> String {
    if checks.is_empty() {
        return String::new();
    }
    let width = checks
        .iter()
        .map(|check| step_label(check).len())
        .max()
        .unwrap_or(0);
    let mut text = String::from(
        "the editor may now run these checks (each <name> is filled in for the root you check):\n",
    );
    let mut file = "";
    for check in checks {
        if check.file != file {
            file = &check.file;
            text.push_str(&format!("  {file}\n"));
        }
        text.push_str(&format!(
            "    {:width$}  {}\n",
            step_label(check),
            command_with_named_parts(&check.command)
        ));
    }
    text
}

/// The test settings the editor may now run tests with, one line a key under its file; nothing
/// when there are none.
fn test_commands_text(tests: &[TestSettingToTrust]) -> String {
    if tests.is_empty() {
        return String::new();
    }
    let lines = tests.iter().enumerate().map(|(at, test)| {
        let new_file = at == 0 || tests[at - 1].file != test.file;
        let heading = match new_file {
            true => format!("  {}\n", test.file.escape_debug()),
            false => String::new(),
        };
        let value = command_with_named_parts(&test.value);
        format!("{heading}    {:20}  {value}\n", test.key)
    });
    std::iter::once("the editor may now run tests with these settings:\n".to_string())
        .chain(lines)
        .collect()
}

/// `step 2 (Persistence)`, or `step 2` for a step with no name.
fn step_label(check: &CheckToTrust) -> String {
    match check.title.as_str() {
        "" => format!("step {}", check.step),
        title => format!("step {} ({title})", check.step),
    }
}

/// The command with each `{= name =}` or `{= name|filter =}` written `<name>`.
fn command_with_named_parts(command: &str) -> String {
    let part = Regex::new(r"\{=\s*(\w+)[^=]*=\}").expect("a fixed pattern");
    part.replace_all(command, "<$1>").into_owned()
}

fn revoked_text(root: &Path, was_there: bool) -> String {
    if was_there {
        format!("no longer trusted: {}\n", root.display())
    } else {
        format!("was not trusted: {}\n", root.display())
    }
}
