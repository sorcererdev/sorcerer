//! The wiring: the real adapters for a project, put together once for a command.

use std::sync::Arc;

use sorcerer_core::Result;
use sorcerer_core::adapters::files_view::FilesView;
use sorcerer_core::adapters::grammar::GrammarCache;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::project::Project;
use sorcerer_core::ports::env::Env;

use crate::adapters::cached_grammars::CachedGrammars;
use crate::adapters::disk_workspace::DiskWorkspace;
use crate::adapters::generator_dir::GeneratorDirs;
use crate::adapters::json_holes::JsonHoles;
use crate::adapters::json_report::JsonReport;
use crate::adapters::jsonl_generation_store::JsonlGenerationStore;
use crate::adapters::process_check_runner::ProcessCheckRunner;
use crate::adapters::query_anchors::QueryAnchors;
use crate::adapters::query_shapes::QueryShapes;
use crate::adapters::regions_toml::load_regions;
use crate::adapters::sequence_dir::SequenceDirs;
use crate::adapters::system_clock::SystemClock;
use crate::adapters::timestamp_file::TimestampFile;
use crate::adapters::toml_records::TomlRecords;
use crate::domain::region::DeclaredRegions;
use crate::ports::clock::Clock;
use crate::usecases::apply_plan::ApplyDeps;
use crate::usecases::choices_for::InputSources;
use crate::usecases::open_holes::HolesDeps;
use crate::usecases::plan_generation::PlanDeps;
use crate::usecases::run_check::CheckDeps;
use crate::usecases::sequence_status::StatusDeps;

/// Every adapter a command may use, for one project.
pub struct Wired {
    pub project: Arc<Project>,
    pub view: FilesView,
    pub generators: GeneratorDirs,
    /// The sequences (`.sorcerer/spellbook/sequences/`), read against the generators.
    pub sequences: SequenceDirs,
    pub grammars: CachedGrammars,
    /// Where an `insert` edit's phrase points, over the same grammars.
    pub anchors: QueryAnchors<CachedGrammars>,
    /// The shape of a file's types (for the domain model), over the same grammars.
    pub shapes: QueryShapes<CachedGrammars>,
    pub fences: Fences,
    pub workspace: DiskWorkspace,
    pub generations: JsonlGenerationStore,
    pub timestamps: TimestampFile,
    pub holes: JsonHoles,
    pub report: JsonReport,
    pub clock: Arc<dyn Clock>,
    /// `regions.toml`, read when the wiring is made (once per command or server request).
    pub regions: DeclaredRegions,
    /// The aggregates' records, read from the disk.
    pub records: TomlRecords<'static>,
    /// Where a sequence's checks run.
    pub check_runner: ProcessCheckRunner,
}

/// Builds the wiring for a project; the tests pass their own (vendored grammars, a fixed clock).
pub type Wire<'a> = &'a dyn Fn(Project) -> Result<Wired>;

/// The real wiring: the user's grammar cache and the system clock.
pub fn live(project: Project, env: &dyn Env) -> Result<Wired> {
    wired(project, GrammarCache::user(env), Arc::new(SystemClock))
}

/// The wiring over a grammar cache and a clock.
pub fn wired(project: Project, cache: GrammarCache, clock: Arc<dyn Clock>) -> Result<Wired> {
    let project = Arc::new(project);
    let fences = Fences::for_project(&project)?;
    Ok(Wired {
        view: FilesView::new(project.clone(), cache.clone()),
        generators: GeneratorDirs::new(project.clone()),
        sequences: SequenceDirs::new(project.clone()),
        anchors: QueryAnchors::new(CachedGrammars {
            languages: project.languages.clone(),
            cache: cache.clone(),
        }),
        shapes: QueryShapes::new(CachedGrammars {
            languages: project.languages.clone(),
            cache: cache.clone(),
        }),
        grammars: CachedGrammars {
            languages: project.languages.clone(),
            cache: cache.clone(),
        },
        workspace: DiskWorkspace {
            root: project.root.clone(),
            fences: fences.clone(),
        },
        generations: JsonlGenerationStore::for_project(&project)?,
        timestamps: TimestampFile::for_project(&project)?,
        holes: JsonHoles::for_project(&project)?,
        report: JsonReport::for_project(&project)?,
        regions: load_regions(&project),
        records: TomlRecords {
            view: Box::new(FilesView::new(project.clone(), cache.clone())),
            root: project.root.clone(),
        },
        check_runner: ProcessCheckRunner::default(),
        fences,
        clock,
        project,
    })
}

impl Wired {
    /// Where a generator's inputs read the project: its files on disk and their shapes.
    pub fn input_sources(&self) -> InputSources<'_> {
        InputSources::new(&self.view, &self.shapes, &self.records)
    }

    pub fn plan_deps(&self) -> PlanDeps<'_> {
        PlanDeps {
            view: &self.view,
            project_root: &self.project.root,
            grammars: &self.grammars,
            anchors: &self.anchors,
            shapes: &self.shapes,
            records: &self.records,
            generators: &self.generators,
            fences: &self.fences,
            clock: self.clock.as_ref(),
            timestamps: &self.timestamps,
            regions: &self.regions,
        }
    }

    pub fn apply_deps(&self) -> ApplyDeps<'_> {
        ApplyDeps {
            workspace: &self.workspace,
            generations: &self.generations,
            holes: &self.holes,
            clock: self.clock.as_ref(),
            grammars: &self.grammars,
            timestamps: &self.timestamps,
        }
    }

    pub fn holes_deps(&self) -> HolesDeps<'_> {
        HolesDeps {
            view: &self.view,
            holes: &self.holes,
        }
    }

    /// What working out a checklist reads, over these sources (one per request): the holes are
    /// looked for in the same files as everything else, so in the editor both read its buffers.
    /// A check's files are also read from the disk, which is what its command runs over.
    pub fn status_deps<'a>(&'a self, sources: &'a InputSources<'a>) -> StatusDeps<'a> {
        StatusDeps {
            sources,
            on_disk: &self.view,
            generators: &self.generators,
            holes: HolesDeps {
                view: sources.view,
                holes: &self.holes,
            },
            generations: &self.generations,
        }
    }

    /// What running a check reads and writes, over these sources (one per request).
    pub fn check_deps<'a>(&'a self, sources: &'a InputSources<'a>) -> CheckDeps<'a> {
        CheckDeps {
            status: self.status_deps(sources),
            runner: &self.check_runner,
            workspace: &self.workspace,
            clock: self.clock.as_ref(),
            project_root: &self.project.root,
        }
    }
}
