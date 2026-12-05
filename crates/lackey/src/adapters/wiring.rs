//! The live wiring: the agent on `claude`, the stores under `.sorcerer/state/lackey/`, the
//! ledger, the system clock, the project's context. The editor is the caller's: the server's,
//! or the command line's disk editor.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use sorcerer_core::adapters::fenced_links_cache::FencedLinksCache;
use sorcerer_core::adapters::grammar::GrammarCache;
use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
use sorcerer_core::domain::config::ProviderConfig;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::project::Project;
use sorcerer_models::adapters::anthropic;

use crate::adapters::claude_agent::ClaudeAgent;
use crate::adapters::json_permissions::JsonPermissions;
use crate::adapters::jsonl_task_store::JsonlTaskStore;
use crate::adapters::markdown_journal::MarkdownJournal;
use crate::adapters::notes_dir::NotesDir;
use crate::adapters::project_context::FilesContext;
use crate::adapters::state_files::StateFiles;
use crate::adapters::system_clock::SystemClock;
use crate::domain::config::lackey_config;
use crate::domain::token_cost::Prices;
use crate::ports::agent::Agent;
use crate::ports::clock::Clock;
use crate::ports::editor::Editor;
use crate::usecases::run_task::TaskDeps;

/// Builds the agent for a project; the tests give a scripted one or the fake `claude`.
pub type WireAgent = Arc<dyn Fn(&Project) -> Result<Arc<dyn Agent>> + Send + Sync>;

/// The live agents: `claude` from `[model.providers.claude] runner`, else on PATH, with this
/// program as its helpers. They share one fenced-links cache per project root for as long as
/// the returned builder lives (the server's life), so a task's start walks only what changed.
pub fn live_agents() -> WireAgent {
    let caches: Mutex<HashMap<PathBuf, Arc<FencedLinksCache>>> = Mutex::new(HashMap::new());
    Arc::new(move |project| {
        let links = links_cache_for(&caches, project)?;
        let me = std::env::current_exe()?;
        let agent = ClaudeAgent::new(&claude_settings(project), me, Fences::for_project(project)?)
            .with_links_cache(links);
        Ok(Arc::new(agent) as Arc<dyn Agent>)
    })
}

/// The project's fenced-links cache, made on its first task.
fn links_cache_for(
    caches: &Mutex<HashMap<PathBuf, Arc<FencedLinksCache>>>,
    project: &Project,
) -> Result<Arc<FencedLinksCache>> {
    let mut caches = caches
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(cache) = caches.get(&project.root) {
        return Ok(cache.clone());
    }
    let cache = Arc::new(FencedLinksCache::for_project(project)?);
    caches.insert(project.root.clone(), cache.clone());
    Ok(cache)
}

/// The `[model.providers.claude]` table, or the defaults.
pub fn claude_settings(project: &Project) -> ProviderConfig {
    project
        .config
        .model
        .providers
        .get("claude")
        .cloned()
        .unwrap_or_default()
}

/// Everything a task needs, over the project's files, with the given editor, agent and clock.
pub fn task_deps(
    project: &Project,
    cache: GrammarCache,
    editor: Arc<dyn Editor>,
    agent: Arc<dyn Agent>,
    clock: Arc<dyn Clock>,
) -> Result<TaskDeps> {
    let state = StateFiles::for_project(project)?;
    let fences = Fences::for_project(project)?;
    Ok(TaskDeps {
        agent,
        editor,
        tasks: Arc::new(JsonlTaskStore::at(state.tasks())),
        journal: Arc::new(MarkdownJournal::at(state.task_dirs())),
        permissions: Arc::new(JsonPermissions::at(state.permissions())),
        ledger: Arc::new(JsonlLedger::for_project(project)?),
        clock,
        context: Arc::new(FilesContext {
            project: Arc::new(project.clone()),
            cache,
            fences: fences.clone(),
        }),
        fences,
        root: project.root.clone(),
        config: lackey_config(project)?,
        prices: Prices {
            known: anthropic::shipped_price,
            dearest: anthropic::dearest_shipped_price(),
        },
        process_ended: sorcerer_core::adapters::platform::process::has_ended,
        decider: None,
    })
}

/// The system clock.
pub fn system_clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock)
}

/// Where the notes of a project go, with the notes kept in the old place (under the state
/// directory) moved there first.
pub fn notes_dir(project: &Project) -> Result<NotesDir> {
    let notes = NotesDir::for_project(project);
    notes.move_from(&StateFiles::for_project(project)?.old_notes());
    Ok(notes)
}
