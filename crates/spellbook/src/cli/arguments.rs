//! The command line's grammar: the arguments and subcommands `spellbook` accepts.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "spellbook",
    version,
    about = "A project's conventions as data: generators with holes"
)]
pub(super) struct Cli {
    #[command(subcommand)]
    pub(super) cmd: Cmd,
}

#[derive(Subcommand, Debug)]
pub(super) enum Cmd {
    /// Copy a pack's .sorcerer/ (generators, rules, regions, config) into this project and
    /// record where it came from in .sorcerer/pack.toml; --update takes a newer revision of it
    Init {
        /// The pack: a git URL or a path to a local repository, with @REV for a tag, branch or
        /// commit. With --update it is optional: the recorded repository's default branch
        #[arg(long, value_name = "REPO[@REV]", required_unless_present = "update")]
        pack: Option<String>,
        /// Update the pack recorded in .sorcerer/pack.toml: untouched files take the new
        /// revision, changed ones are kept and the pack's copy goes under .sorcerer/pack-new/
        #[arg(long)]
        update: bool,
    },
    /// The project's generators and the inputs each asks for
    List,
    /// One generator: its inputs and their choices now, its files, its holes, its examples;
    /// --form shows the form an editor draws for it instead
    Show(ShowArgs),
    /// Write every file of a generator after showing them; --plan only shows them
    New {
        generator: String,
        /// An input's value (repeat it for each input)
        #[arg(long = "set", value_name = "INPUT=VALUE")]
        set: Vec<String>,
        /// Show the files and holes, write nothing
        #[arg(long)]
        plan: bool,
        /// Print what happened as JSON (for an agent or a script)
        #[arg(long)]
        json: bool,
    },
    /// Fix the finding on a line with one of its rule's fixes, after showing the change;
    /// --plan only shows it
    Fix {
        /// The finding's place, FILE:LINE
        #[arg(value_name = "FILE:LINE")]
        at: String,
        /// The rule, when two rules find something on the line
        #[arg(long)]
        rule: Option<String>,
        /// Which fix: its number from 1, or its label (the first when not given)
        #[arg(long = "fix", value_name = "N|LABEL")]
        fix: Option<String>,
        /// An input's value (repeat it for each input)
        #[arg(long = "set", value_name = "INPUT=VALUE")]
        set: Vec<String>,
        /// Show the change, write nothing
        #[arg(long)]
        plan: bool,
        /// Print the plan (or what was applied) as JSON
        #[arg(long)]
        json: bool,
    },
    /// The holes still open: placeholders a generation left that nobody has filled yet
    Holes {
        /// Only the holes in these files
        files: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Run the project's rules over the project, or only the named files
    // the forms that do not mix, so the line under a refused mix does not show one
    #[command(override_usage = "spellbook check [--json] [FILES]...\n       \
                                spellbook check [--json] --since REV\n       \
                                spellbook check [--json] --baseline\n       \
                                spellbook check [--json] --texts FILE")]
    Check {
        /// Only these files
        files: Vec<PathBuf>,
        /// Only the findings on lines changed since this commit (and every region)
        #[arg(long, value_name = "REV", conflicts_with = "files")]
        since: Option<String>,
        /// Record today's findings as known debt in .sorcerer/spellbook/baseline.toml
        #[arg(long, conflicts_with_all = ["files", "since"])]
        baseline: bool,
        /// Check texts not on disk instead: a JSON file (`-` for standard input) of
        /// {"files": [{"path": …, "text": …}]}, each text read as the file at its path. Only the
        /// rules run (no regions), and nothing is saved
        #[arg(long, value_name = "FILE", conflicts_with_all = ["files", "since", "baseline"])]
        texts: Option<PathBuf>,
        /// Print the findings as JSON (for an agent or a script)
        #[arg(long)]
        json: bool,
    },
    /// The rules that look at a file: what the project's conventions ask of it
    Rules {
        /// The file (a path inside the project)
        file: PathBuf,
        /// Print the rules as JSON (for an agent or a script)
        #[arg(long)]
        json: bool,
    },
    /// Write again the files spellbook owns and refresh the owned regions (the lists spellbook
    /// keeps between their markers) from the files on disk
    Sync(SyncArgs),
    /// The aggregates spellbook reads from the code (the domain model): the list, or one
    /// aggregate's root, owned types, references, owner and methods
    Model {
        /// An aggregate's name (`Workout`, or `workouts::Workout` when two features have one),
        /// or the path of a file, which also says why it is not read as an aggregate
        #[arg(value_name = "NAME|FILE")]
        aggregate: Option<String>,
        /// Print the aggregate (or the list) as JSON (for an agent or a script)
        #[arg(long)]
        json: bool,
    },
    /// The tables the project's tables input lays out for an aggregate: each table and its
    /// columns, the choices not reviewed yet, and the record they were seeded from
    Tables(TablesArgs),
    /// The project's sequences; with one named, where a root stands in it: each step done,
    /// partial (and why), not started, or waiting
    Steps(StepsArgs),
    /// Where a root stands: its steps in every sequence, the holes under each, and every other
    /// root's progress; with no root named, the one worked on last
    Status(StatusArgs),
    /// Run the tests for a line (FILE:LINE), a file's tests (FILE), or every test (no FILE),
    /// with the commands the language's [test] table names
    Test(TestArgs),
    /// Where a file's tests are (FILE:LINE: the tests for the unit there); from a test, the
    /// code it tests
    #[command(name = "tests-for")]
    TestsFor {
        /// The place, FILE or FILE:LINE
        #[arg(value_name = "FILE[:LINE]")]
        at: String,
        /// Print the places as JSON
        #[arg(long)]
        json: bool,
    },
    /// Whether spellbook can run here: generators, languages and their holes, conjure, trust,
    /// the records
    Doctor,
    /// The editor's language server, over standard input and output
    Lsp,
    /// Let the editor's server run spellbook in this project although its config runs code
    Trust {
        /// Take the project off the trust list instead
        #[arg(long)]
        revoke: bool,
    },
}

/// `spellbook test [FILE[:LINE]] [--last | --failed] [--json | --quickfix]`.
#[derive(Args, Debug)]
pub struct TestArgs {
    /// The place: FILE:LINE runs the tests for the line, FILE the file's tests; none runs every
    /// test
    #[arg(value_name = "FILE[:LINE]", conflicts_with_all = ["last", "failed"])]
    pub at: Option<String>,
    /// Run the last run again
    #[arg(long, conflicts_with = "failed")]
    pub last: bool,
    /// Run again the tests that failed in the last run
    #[arg(long)]
    pub failed: bool,
    /// Print the run as JSON when it ends (nothing while it runs)
    #[arg(long, conflicts_with = "quickfix")]
    pub json: bool,
    /// Print each failure as `path:line:1: test: message`, for an editor's quickfix list
    #[arg(long)]
    pub quickfix: bool,
}

/// `spellbook sync [--init NAME | --own GENERATOR --set INPUT=VALUE…] [--check] [--plan]
/// [--json]`.
#[derive(Args, Debug)]
pub struct SyncArgs {
    /// Set up the region NAME in every file it matches that has no markers for it yet
    #[arg(long, value_name = "NAME", conflicts_with = "own")]
    pub init: Option<String>,
    /// Take GENERATOR's owned files over: write them whole, in place of the files there,
    /// and list them in owned.toml (with --set for its inputs)
    #[arg(long, value_name = "GENERATOR")]
    pub own: Option<String>,
    /// An input's value for --own (repeat it for each input)
    #[arg(long = "set", value_name = "INPUT=VALUE", requires = "own")]
    pub set: Vec<String>,
    /// Write nothing; exit 1 when an owned file or a region is out of date, or a region is
    /// not set up (for hooks and CI)
    #[arg(long)]
    pub check: bool,
    /// Show the refresh, write nothing
    #[arg(long)]
    pub plan: bool,
    /// Print the plan (or what was applied) as JSON
    #[arg(long)]
    pub json: bool,
}

/// `spellbook show <generator> [--form [--set INPUT=VALUE]…]`.
#[derive(Args, Debug)]
pub struct ShowArgs {
    pub generator: String,
    /// The form an editor's generator window draws: each input's label, control and value
    #[arg(long)]
    pub form: bool,
    /// An input's value for the form (repeat it for each input)
    #[arg(long = "set", value_name = "INPUT=VALUE", requires = "form")]
    pub set: Vec<String>,
}

/// `spellbook tables <root> [--set tables=…] [--json]`.
#[derive(Args, Debug)]
pub struct TablesArgs {
    /// The aggregate's root (`Workout`, or `workouts::Workout` when two features have one)
    pub root: String,
    /// A change to the tables, as the tables input takes it (`tables=ADDRESS=VALUE,…`)
    #[arg(long = "set", value_name = "INPUT=VALUE")]
    pub set: Vec<String>,
    /// Print the tables as a template reads them, as JSON
    #[arg(long)]
    pub json: bool,
}

/// `spellbook steps [<sequence> --set root=NAME [--check] [--json]]`.
#[derive(Args, Debug)]
pub struct StepsArgs {
    /// The sequence (none lists them)
    pub sequence: Option<String>,
    /// The root, as the sequence's input takes it (`root=Workout`)
    #[arg(long = "set", value_name = "INPUT=VALUE")]
    pub set: Vec<String>,
    /// Run the check of each step whose files are there with no hole open, keep the results in
    /// the record, then print
    #[arg(long)]
    pub check: bool,
    /// Print the checklist as JSON, as the editor's server replies it
    #[arg(long)]
    pub json: bool,
}

/// `spellbook status [ROOT] [--json]`.
#[derive(Args, Debug)]
pub struct StatusArgs {
    /// The root (`Workout`, or `workouts::Workout` when two features have one); none shows the
    /// one worked on last
    pub root: Option<String>,
    /// Print the status as JSON, as the editor's server replies it
    #[arg(long)]
    pub json: bool,
}
