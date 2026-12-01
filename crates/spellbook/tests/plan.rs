//! Inputs, templates and the plan, on a copy of bistro with the vendored grammars.

mod support;

use sorcerer_core::adapters::files_view::FilesView;
use sorcerer_core::domain::template_blocks::Datum;
use spellbook::adapters::generator_dir::{generator_named, generators_in};
use spellbook::domain::generator::Generator;
use spellbook::domain::inputs::{Given, InputStop, Values, input_stop_text};
use spellbook::usecases::choices_for::{InputSources, Resolved, choices_for, resolve_inputs};
use support::*;

fn given(pairs: &[(&str, &str)]) -> Given {
    Given(
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
    )
}

/// The project as inputs read it: its files, and no shape reader (no input here is a root).
fn sources(view: &FilesView) -> InputSources<'_> {
    InputSources::new(view, &NoShapes, &NoRecords)
}

/// The command generator and a view of the project at a directory.
fn command_in(dir: &std::path::Path) -> (Generator, FilesView) {
    let (project, view) = project_with_vendored_grammars(dir);
    let generator = generators_in(&project).remove(0).unwrap();
    (generator, view)
}

fn ready(resolved: Resolved) -> Values {
    match resolved {
        Resolved::Ready(values) => values,
        Resolved::Stop(stop) => panic!("stopped: {}", input_stop_text(&stop)),
    }
}

fn stopped(resolved: Resolved) -> InputStop {
    match resolved {
        Resolved::Stop(stop) => stop,
        Resolved::Ready(values) => panic!("ready: {values:?}"),
    }
}

#[test]
fn app_is_taken_when_one_folder_has_main_py() {
    let dir = bistro_project();
    let (generator, view) = command_in(dir.path());
    let values = ready(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("command", "cancel_table")]),
    ));
    assert_eq!(values.get("app"), Some("bistro"));
    assert_eq!(values.get("service"), Some("booking"));
}

#[test]
fn services_are_the_folders_holding_models() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/kitchen/models/__init__.py", "");
    let (generator, view) = command_in(dir.path());
    assert_eq!(
        choices_for(&sources(&view), &generator, &Given::default(), "service"),
        Ok(vec!["booking".to_string(), "kitchen".to_string()])
    );
}

#[test]
fn a_star_is_one_segment() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/web/x/main.py", "");
    let (generator, view) = command_in(dir.path());
    assert_eq!(
        choices_for(&sources(&view), &generator, &Given::default(), "app"),
        Ok(vec!["bistro".to_string()])
    );
}

#[test]
fn a_given_value_not_among_the_choices_lists_them() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/kitchen/models/__init__.py", "");
    let (generator, view) = command_in(dir.path());
    let stop = stopped(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("service", "bar"), ("command", "x")]),
    ));
    assert_eq!(
        input_stop_text(&stop),
        "service: \"bar\" is not one of: booking, kitchen"
    );
}

#[test]
fn a_missing_input_stops_with_its_label_and_choices() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/kitchen/models/__init__.py", "");
    let (generator, view) = command_in(dir.path());
    let stop = stopped(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("command", "x")]),
    ));
    assert_eq!(
        input_stop_text(&stop),
        "The service it belongs to is missing"
    );
    assert_eq!(stop.input(), Some("service"));
    assert_eq!(stop.choices(), ["booking", "kitchen"]);
}

#[test]
fn a_missing_ident_stops_with_its_label() {
    let dir = bistro_project();
    let (generator, view) = command_in(dir.path());
    let stop = stopped(resolve_inputs(
        &sources(&view),
        &generator,
        &Given::default(),
    ));
    assert_eq!(
        input_stop_text(&stop),
        "The command, a verb phrase (cancel_booking, close_table) is missing"
    );
}

#[test]
fn an_ident_that_is_not_a_name_is_refused() {
    let dir = bistro_project();
    let (generator, view) = command_in(dir.path());
    let stop = stopped(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("command", "x/y")]),
    ));
    assert!(matches!(stop, InputStop::NotAName { .. }), "{stop:?}");
}

#[test]
fn an_ident_in_any_case_form_is_the_same_words() {
    let dir = bistro_project();
    let (generator, view) = command_in(dir.path());
    for typed in ["cancel_table", "CancelTable", "cancel-table", "cancelTable"] {
        let values = ready(resolve_inputs(
            &sources(&view),
            &generator,
            &given(&[("command", typed)]),
        ));
        assert_eq!(values.get("command_"), Some("cancel_table"), "{typed}");
        assert_eq!(values.get("Command"), Some("CancelTable"), "{typed}");
    }
}

#[test]
fn derive_sees_inputs_and_earlier_derives() {
    let dir = bistro_project();
    let (generator, view) = command_in(dir.path());
    let values = ready(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("command", "CancelTable")]),
    ));
    assert_eq!(values.get("dir"), Some("src/bistro/booking/commands"));
    assert_eq!(
        values.get("module"),
        Some("bistro.booking.commands.cancel_table")
    );
    assert_eq!(values.inputs().len(), 3);
}

#[test]
fn the_command_template_renders_three_placeholder_holes() {
    use spellbook::domain::holes::{HoleBook, HoleOrigin};
    use spellbook::domain::holes_table::placeholder;
    use spellbook::domain::template::render;

    let dir = bistro_project();
    let (generator, view) = command_in(dir.path());
    let values = ready(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("command", "cancel_table")]),
    ));
    let python = loaded("python");
    let placeholder_of = |kind: &str, name: &str, instruction: &str| {
        placeholder(&python.language, kind, name, instruction).map_err(|e| e.to_string())
    };
    let main = render(
        &generator.templates["command.py.dt"],
        &values,
        &generator.holes,
        &placeholder_of,
    )
    .unwrap();
    let test = render(
        &generator.templates["command__test.py.dt"],
        &values,
        &generator.holes,
        &placeholder_of,
    )
    .unwrap();
    let holes = HoleBook::default()
        .with_file("cancel_table.py", &main.holes)
        .unwrap()
        .with_file("cancel_table__test.py", &test.holes)
        .unwrap()
        .holes();
    let placeholders: Vec<(&str, &str, u32)> = holes
        .iter()
        .filter(|hole| hole.source == HoleOrigin::Placeholder)
        .map(|hole| {
            (
                hole.name.as_str(),
                hole.places[0].file.as_str(),
                hole.places[0].line,
            )
        })
        .collect();
    assert_eq!(
        placeholders,
        [
            ("field", "cancel_table.py", 10),
            ("type", "cancel_table.py", 10),
            ("handle", "cancel_table.py", 30)
        ]
    );
    let field = holes.iter().find(|hole| hole.name == "field").unwrap();
    assert_eq!(field.places[1].file, "cancel_table__test.py");
    let lines: Vec<&str> = main.text.lines().collect();
    assert_eq!(lines[0], "\"\"\"Cancel table.\"\"\"");
    assert_eq!(lines[9], "    todo_field: object");
    assert_eq!(
        lines[29],
        "        raise NotImplementedError(\"hole handle: its first case, from the test file beside it\")"
    );
}

/// A generator `tiny` with one ident input and one edit.
fn write_tiny(root: &std::path::Path, create: &str, body: &str, templates: &[(&str, &str)]) {
    let toml = format!(
        "name = \"Tiny\"\nlanguage = \"python\"\n\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n\n[[edits]]\ncreate = \"{create}\"\n{body}\n"
    );
    write_generator(root, "tiny", &toml, templates);
}

/// Every file under a directory and its bytes, to see that nothing changed.
fn tree_of(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(tree_of(&path));
        } else {
            found.push((path.clone(), std::fs::read(&path).unwrap()));
        }
    }
    found.sort();
    found
}

#[test]
fn the_command_plan_has_three_files_one_skipped_and_three_holes() {
    use spellbook::domain::plan::FileStatus;

    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("command", &[("command", "cancel_table")]).unwrap();
    let files: Vec<(&str, FileStatus)> = plan
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.status))
        .collect();
    assert_eq!(
        files,
        [
            (
                "src/bistro/booking/commands/__init__.py",
                FileStatus::Skipped
            ),
            (
                "src/bistro/booking/commands/cancel_table.py",
                FileStatus::New
            ),
            (
                "src/bistro/booking/commands/cancel_table__test.py",
                FileStatus::New
            ),
        ]
    );
    let holes: Vec<&str> = plan
        .placeholder_holes()
        .iter()
        .map(|h| h.name.as_str())
        .collect();
    assert_eq!(holes, ["field", "type", "handle"]);
    assert_eq!(plan.id.len(), 8);
    assert_eq!(plan.files[1].lines, 30);
}

#[test]
fn the_plan_writes_nothing() {
    let dir = bistro_project();
    let before = tree_of(dir.path());
    let rig = PlanRig::new(dir.path());
    rig.plan("command", &[("command", "cancel_table")]).unwrap();
    assert_eq!(tree_of(dir.path()), before);
}

#[test]
fn a_path_out_of_the_project_fails_the_plan() {
    use spellbook::domain::plan::PlanStop;

    for create in [
        "../x.py",
        "/abs/x.py",
        "C:\\\\x.py",
        ".sorcerer/x.py",
        ".git/x",
        "src/.env.local",
        "src/../../x.py",
    ] {
        let dir = bistro_project();
        write_tiny(dir.path(), create, "text = \"\"", &[]);
        let rig = PlanRig::new(dir.path());
        let stop = rig.plan("tiny", &[("name", "x")]).unwrap_err();
        assert!(
            matches!(stop, PlanStop::PathRefused { .. }),
            "{create}: {stop:?}"
        );
    }
}

#[test]
fn an_existing_file_fails_the_plan_by_default() {
    use spellbook::domain::plan::{PlanStop, plan_stop_text};

    let dir = bistro_project();
    write_file(
        dir.path(),
        "src/bistro/booking/commands/cancel_table.py",
        "x = 1\n",
    );
    let rig = PlanRig::new(dir.path());
    let stop = rig
        .plan("command", &[("command", "cancel_table")])
        .unwrap_err();
    assert_eq!(
        stop,
        PlanStop::Exists {
            path: "src/bistro/booking/commands/cancel_table.py".into()
        }
    );
    assert!(plan_stop_text(&stop).contains("is there already"));
}

#[test]
fn a_template_whose_placeholder_does_not_parse_fails_with_template_and_line() {
    use spellbook::domain::plan::{PlanStop, plan_stop_text};

    let dir = bistro_project();
    write_tiny(
        dir.path(),
        "src/{= name =}.py",
        "template = \"tiny.py.dt\"",
        &[(
            "tiny.py.dt",
            "import os\n\nx = ({= ? h: expr | the value =})\n",
        )],
    );
    let rig = PlanRig::new(dir.path());
    let stop = rig.plan("tiny", &[("name", "x")]).unwrap_err();
    let PlanStop::DoesNotParse {
        template,
        file,
        line,
    } = &stop
    else {
        panic!("{stop:?}");
    };
    assert_eq!(
        (template.as_str(), file.as_str()),
        ("templates/tiny.py.dt", "src/x.py")
    );
    assert!(*line >= 3, "{line}");
    assert!(plan_stop_text(&stop).contains("would not parse"));
}

#[test]
fn a_file_no_language_covers_is_not_parsed() {
    use spellbook::domain::plan::FileStatus;

    let dir = bistro_project();
    write_tiny(dir.path(), "src/{= name =}.txt", "text = \"<div\"", &[]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("tiny", &[("name", "x")]).unwrap();
    assert_eq!(plan.files[0].status, FileStatus::New);
    assert_eq!(plan.files[0].text, "<div");
}

#[test]
fn a_placeholder_hole_in_an_uncovered_file_is_refused() {
    use spellbook::domain::plan::{PlanStop, plan_stop_text};

    let dir = bistro_project();
    write_tiny(
        dir.path(),
        "src/{= name =}.txt",
        "template = \"page.html.dt\"",
        &[("page.html.dt", "<p>{= ? body: block | the page =}</p>\n")],
    );
    let rig = PlanRig::new(dir.path());
    let stop = rig.plan("tiny", &[("name", "x")]).unwrap_err();
    assert_eq!(
        plan_stop_text(&stop),
        "no language covers src/x.txt, so its hole body has no placeholder"
    );
    assert!(matches!(stop, PlanStop::NoLanguageForHole { .. }));
}

const KINDED_TOML: &str = r#"
name = "Kinded"
language = "python"

[inputs.kind]
type    = "enum"
choices = ["command", "query"]
default = "command"
prompt  = "command or query"

[inputs.thing]
type   = "ident"
prompt = "the thing"

[[edits]]
create = "src/{= thing|snake =}.py"
text   = ""
"#;

fn kinded_in(dir: &std::path::Path) -> (Generator, FilesView) {
    write_generator(dir, "kinded", KINDED_TOML, &[]);
    let (project, view) = project_with_vendored_grammars(dir);
    let generator = spellbook::adapters::generator_dir::generator_named(&project, "kinded")
        .unwrap()
        .unwrap();
    (generator, view)
}

#[test]
fn fixed_choices_are_the_choices_with_no_project_files_needed() {
    let dir = bistro_project();
    let (generator, view) = kinded_in(dir.path());
    // `kind` comes before `thing`, but even asked of a later input's state it is just the list
    assert_eq!(
        choices_for(&sources(&view), &generator, &Given::default(), "kind"),
        Ok(vec!["command".to_string(), "query".to_string()])
    );
}

#[test]
fn a_fixed_choice_given_is_checked_and_the_default_stands_in() {
    let dir = bistro_project();
    let (generator, view) = kinded_in(dir.path());
    let values = ready(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("thing", "x")]),
    ));
    assert_eq!(values.get("kind"), Some("command"));
    let values = ready(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("thing", "x"), ("kind", "query")]),
    ));
    assert_eq!(values.get("kind"), Some("query"));
    match stopped(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("thing", "x"), ("kind", "service")]),
    )) {
        InputStop::NotAChoice { choices, .. } => assert_eq!(choices, ["command", "query"]),
        other => panic!("{other:?}"),
    }
}

const WIRE_TOML: &str = r#"
name     = "Wire"
summary  = "A command takes one more port"
language = "python"

[inputs.unit]
type   = "ident"
prompt = "The command"

[inputs.port]
type   = "ident"
prompt = "The port"

[derive]
Unit   = "{= unit|pascal =}"
Port   = "{= port|pascal =}"
module = "src/bistro/booking/commands/{= unit|snake =}.py"

[[edits]]
insert = "{= module =}"
at     = "end of imports"
text   = "from bistro.booking.ports.{= port =}.{= port =} import {= Port =}"
unless = { matches = "import .*\\b{= Port =}\\b" }

[[edits]]
insert = "{= module =}"
at     = "end of parameters in {= Unit =}.__init__"
text   = "{= port =}: {= Port =}"
unless = { matches = "\\b{= port =}: {= Port =}\\b" }

[[edits]]
insert = "{= module =}"
at     = "end of function {= Unit =}.__init__"
text   = "self.{= port =} = {= port =}"
unless = { matches = "self\\.{= port =} = {= port =}" }

[[edits]]
insert     = "src/bistro/booking/commands/{= unit|snake =}__nope.py"
at         = "end of imports"
text       = "x = 1"
on_missing = "skip"
"#;

#[test]
fn inserts_change_a_file_in_one_composed_change_and_a_second_plan_has_nothing_to_do() {
    use spellbook::domain::plan::{Applied, FileStatus, PlanStop};

    let dir = bistro_project();
    write_generator(dir.path(), "wire", WIRE_TOML, &[]);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan("wire", &[("unit", "cancel_booking"), ("port", "clock")])
        .unwrap();
    assert_eq!(plan.files.len(), 1, "{:?}", plan.files);
    let file = &plan.files[0];
    assert_eq!(file.path, "src/bistro/booking/commands/cancel_booking.py");
    assert_eq!(file.status, FileStatus::Changed);
    assert_eq!((file.added, file.removed), (3, 1));
    assert!(
        file.text.contains(
            "import BookingRepository\nfrom bistro.booking.ports.clock.clock import Clock\n"
        ),
        "{}",
        file.text
    );
    assert!(
        file.text.contains(
            "    def __init__(self, bookings: BookingRepository, clock: Clock) -> None:\n"
        ),
        "{}",
        file.text
    );
    assert!(
        file.text
            .contains("        self.bookings = bookings\n        self.clock = clock\n"),
        "{}",
        file.text
    );
    let before = std::fs::read_to_string(dir.path().join(&file.path)).unwrap();
    assert_eq!(
        spellbook::domain::change::apply_changes(&before, &file.changes).unwrap(),
        file.text
    );

    std::fs::write(dir.path().join(&file.path), &file.text).unwrap();
    let again = PlanRig::new(dir.path())
        .plan("wire", &[("unit", "cancel_booking"), ("port", "clock")])
        .unwrap_err();
    assert_eq!(again, PlanStop::NothingToDo(Applied::Generation));
}

#[test]
fn an_insert_whose_phrase_misses_stops_the_plan_naming_it() {
    use spellbook::domain::plan::plan_stop_text;

    let dir = bistro_project();
    write_generator(dir.path(), "wire", WIRE_TOML, &[]);
    let stop = PlanRig::new(dir.path())
        .plan("wire", &[("unit", "nope"), ("port", "clock")])
        .unwrap_err();
    assert_eq!(
        plan_stop_text(&stop),
        "[[edits]] 1 insert (src/bistro/booking/commands/nope.py): the file is not there; nothing was written"
    );
    write_file(
        dir.path(),
        "src/bistro/booking/commands/nope.py",
        "import os\n\n\nclass Other:\n    pass\n",
    );
    let stop = PlanRig::new(dir.path())
        .plan("wire", &[("unit", "nope"), ("port", "clock")])
        .unwrap_err();
    assert_eq!(
        plan_stop_text(&stop),
        "[[edits]] 2 insert (src/bistro/booking/commands/nope.py): `end of parameters in Nope.__init__`: no function `Nope.__init__` in nope.py; nothing was written"
    );
}

// ---- list inputs, loops and branches ----

/// The `listing` generator and a view of bistro with it.
fn listing_in(dir: &std::path::Path) -> (Generator, FilesView) {
    let (project, view) = project_with_vendored_grammars(dir);
    let generator = generator_named(&project, "listing").unwrap().unwrap();
    (generator, view)
}

fn listing_values(fields: &str) -> Resolved {
    let dir = bistro_with_listing();
    let (generator, view) = listing_in(dir.path());
    resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("model", "dish"), ("fields", fields)]),
    )
}

fn items_of(values: &Values, name: &str) -> Vec<Datum> {
    match values.bindings().0.get(name) {
        Some(Datum::List(items)) => items.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

fn part(item: &Datum, name: &str) -> Datum {
    match item {
        Datum::Record(parts) => parts[name].clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_list_input_is_parsed_into_items() {
    let values = ready(listing_values("name:text,dish:ref:dishes,notes:text?"));
    let items = items_of(&values, "fields");
    assert_eq!(items.len(), 3);
    assert_eq!(part(&items[1], "target"), Datum::Text("dishes".into()));
    assert_eq!(part(&items[2], "optional"), Datum::Flag(true));
    assert_eq!(part(&items[0], "target"), Datum::Text(String::new()));
    assert_eq!(part(&items[0], "optional"), Datum::Flag(false));
    // the text is kept as typed, for one-line templates and `[[uses]] with`
    assert_eq!(
        values.get("fields"),
        Some("name:text,dish:ref:dishes,notes:text?")
    );
}

#[test]
fn a_bad_item_names_the_part_and_the_keys() {
    let text = |fields: &str| input_stop_text(&stopped(listing_values(fields)));
    let stop = stopped(listing_values("weight:flaot"));
    assert_eq!(stop.input(), Some("fields"));
    assert_eq!(
        input_stop_text(&stop),
        "\"flaot\" is not a kind: choose int, ref or text."
    );
    assert_eq!(
        text("a:text,,b:int"),
        "There is an empty item: remove the extra comma."
    );
    assert_eq!(
        text("a:text,"),
        "There is an empty item: remove the extra comma."
    );
    assert_eq!(text("a"), "Choose a kind for \"a\".");
    assert_eq!(text("a:text:x:y"), "\"a:text:x:y\" has too many parts.");
    assert_eq!(
        text("Bad Name:text"),
        "\"Bad Name\" is not a name: use letters, digits and _."
    );
}

#[test]
fn an_optional_list_may_be_empty() {
    let dir = bistro_with_listing();
    let toml = LISTING_TOML.replace(
        "prompt  = \"The fields",
        "optional = true\nprompt  = \"The fields",
    );
    write_generator(
        dir.path(),
        "listing",
        &toml,
        &[("listing.py.dt", LISTING_PY)],
    );
    let (generator, view) = listing_in(dir.path());
    let values = ready(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("model", "dish")]),
    ));
    assert!(items_of(&values, "fields").is_empty());
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("listing", &[("model", "dish")]).unwrap();
    assert_eq!(plan.files[0].text, "class Dish:\n");
}

#[test]
fn a_list_renders_one_line_per_item() {
    let dir = bistro_with_listing();
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "listing",
            &[
                ("model", "dish"),
                ("fields", "name:text,price:int,notes:text?"),
            ],
        )
        .unwrap();
    assert_eq!(
        plan.files[0].text,
        "class Dish:\n    name: str\n    price: int\n    notes: str | None\n"
    );
}

#[test]
fn a_list_passes_through_uses() {
    let dir = bistro_with_listing();
    let outer = r#"name     = "Outer"
language = "python"

[inputs.model]
type   = "ident"
prompt = "The model"

[inputs.fields]
type   = "list"
item   = "{name}:{kind}"
prompt = "The fields"

[[uses]]
generator = "listing"
with      = { model = "{= model =}", fields = "{= fields =}" }
"#;
    write_generator(dir.path(), "outer", outer, &[]);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "outer",
            &[
                ("model", "dish"),
                ("fields", "name:text,price:int,notes:text?"),
            ],
        )
        .unwrap();
    let file = plan
        .files
        .iter()
        .find(|file| file.path == "src/bistro/dish.py")
        .unwrap();
    assert_eq!(
        file.text,
        "class Dish:\n    name: str\n    price: int\n    notes: str | None\n"
    );
}

const BRANCHING_TOML: &str = r#"name     = "Branching"
language = "python"

[inputs.kind]
type    = "enum"
choices = ["query", "command"]
prompt  = "query or command"

[[edits]]
create   = "src/bistro/branch.py"
template = "branch.py.dt"
"#;

const BRANCHING_PY: &str = "{= if kind == \"query\" =}\ndef ask():\n    {= ? answer: block | what it returns =}\n{= else =}\ndef do():\n    pass\n{= end =}\n";

fn branching_plan(kind: &str) -> spellbook::domain::plan::Plan {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "branching",
        BRANCHING_TOML,
        &[("branch.py.dt", BRANCHING_PY)],
    );
    let rig = PlanRig::new(dir.path());
    rig.plan("branching", &[("kind", kind)]).unwrap()
}

#[test]
fn an_if_on_a_text_input_branches() {
    assert!(
        branching_plan("query").files[0]
            .text
            .starts_with("def ask():\n    raise NotImplementedError")
    );
    assert_eq!(
        branching_plan("command").files[0].text,
        "def do():\n    pass\n"
    );
}

#[test]
fn a_hole_inside_if_is_listed_only_when_rendered() {
    let names = |plan: &spellbook::domain::plan::Plan| -> Vec<String> {
        plan.holes.iter().map(|hole| hole.name.clone()).collect()
    };
    let query = branching_plan("query");
    assert_eq!(names(&query), ["answer"]);
    assert_eq!(query.holes[0].places[0].line, 2);
    assert!(names(&branching_plan("command")).is_empty());
}

// ---- Window slice 1, task 3: templated defaults and the `project` built-in ----

const NAMED_TOML: &str = r#"name     = "Named"
language = "python"

[inputs.app]
type    = "ident"
prompt  = "The app"
default = "{= project =}"

[inputs.title]
type    = "text"
prompt  = "The title"
default = "{= project|title =}"

[inputs.model]
type   = "ident"
prompt = "The model"

[inputs.plural]
type    = "ident"
prompt  = "The plural"
default = "{= model|plural =}"

[[edits]]
create = "src/{= app =}/{= plural =}.py"
text   = ""
"#;

/// bistro with the `named` generator, in a project folder of this name.
fn named_project_in(folder: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join(folder);
    std::fs::create_dir_all(&root).unwrap();
    copy_tree(&bistro_base(), &root);
    write_generator(&root, "named", NAMED_TOML, &[]);
    (outer, root)
}

fn named_inputs(
    folder: &str,
    inputs: &[(&str, &str)],
) -> std::collections::BTreeMap<String, String> {
    let (_outer, root) = named_project_in(folder);
    PlanRig::new(&root).plan("named", inputs).unwrap().inputs
}

#[test]
fn default_from_the_project_folder() {
    let inputs = named_inputs("sisyphus", &[("model", "task")]);
    assert_eq!(inputs["app"], "sisyphus");
    assert_eq!(inputs["title"], "Sisyphus");
}

#[test]
fn default_from_an_earlier_input() {
    let inputs = named_inputs("sisyphus", &[("model", "task")]);
    assert_eq!(inputs["plural"], "tasks");
}

#[test]
fn a_given_value_beats_the_default() {
    let inputs = named_inputs(
        "sisyphus",
        &[("app", "todo"), ("model", "person"), ("plural", "people")],
    );
    assert_eq!(inputs["app"], "todo");
    assert_eq!(inputs["plural"], "people");
}

#[test]
fn project_folder_of_several_words_is_their_snake_form() {
    let inputs = named_inputs("my app 2", &[("model", "task")]);
    assert_eq!(inputs["app"], "my_app_2");
    assert_eq!(inputs["title"], "My App 2");
}

#[test]
fn project_folder_that_is_not_a_name() {
    use spellbook::domain::plan::PlanStop;

    let (_outer, root) = named_project_in("2048");
    match PlanRig::new(&root).plan("named", &[("model", "task")]) {
        Err(PlanStop::Input(stop)) => assert_eq!(input_stop_text(&stop), "The app is missing"),
        other => panic!("{other:?}"),
    }
}

// ---- Window slice 1, task 4: allow_new and conditional, first uses ----

const FEATURE_TOML: &str = r#"name     = "Feature"
language = "python"

[inputs.feature]
type   = "ident"
prompt = "The feature"

[[edits]]
create = "src/f/{= feature|snake =}/routes.py"
text   = "import os\n"
"#;

const CRUD_TOML: &str = r#"name     = "Crud"
language = "python"

[inputs.feature]
type      = "enum"
one_of    = "features"
allow_new = true
label     = "Feature"
help      = "The feature it belongs to; a new name makes the feature"

[inputs.model]
type   = "ident"
prompt = "The model"

[query.features]
glob  = "src/f/*/routes.py"
value = "parent folder"

[[uses]]
generator = "feature"
with      = { feature = "{= feature =}" }
unless    = { exists = "src/f/{= feature|snake =}" }
first     = true

[[edits]]
insert = "src/f/{= feature|snake =}/routes.py"
at     = "end of imports"
text   = "import {= model|snake =}"
"#;

/// bistro with the `feature` and `crud` generators (crud's TOML as given) and a `workouts`
/// feature on disk.
fn bistro_with_crud(crud_toml: &str) -> tempfile::TempDir {
    let dir = bistro_project();
    write_generator(dir.path(), "feature", FEATURE_TOML, &[]);
    write_generator(dir.path(), "crud", crud_toml, &[]);
    write_file(dir.path(), "src/f/workouts/routes.py", "import os\n");
    dir
}

fn crud_feature(crud_toml: &str, feature: &str) -> Resolved {
    let dir = bistro_with_crud(crud_toml);
    let (project, view) = project_with_vendored_grammars(dir.path());
    let generator = generator_named(&project, "crud").unwrap().unwrap();
    resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("feature", feature), ("model", "set")]),
    )
}

#[test]
fn allow_new_accepts_a_new_name() {
    let values = ready(crud_feature(CRUD_TOML, "projects"));
    assert_eq!(values.get("feature"), Some("projects"));
}

#[test]
fn allow_new_refuses_a_value_that_is_not_a_name() {
    let stop = stopped(crud_feature(CRUD_TOML, "My Feature!"));
    assert_eq!(
        input_stop_text(&stop),
        "feature: \"My Feature!\" is not a name (letters, digits, _, - and spaces)"
    );
}

#[test]
#[allow(non_snake_case)]
fn allow_new_sees_workouts_and_Workouts_as_one() {
    let values = ready(crud_feature(CRUD_TOML, "Workouts"));
    assert_eq!(values.get("feature"), Some("workouts"));
    let dir = bistro_with_crud(CRUD_TOML);
    let (project, _) = project_with_vendored_grammars(dir.path());
    let generator = generator_named(&project, "crud").unwrap().unwrap();
    let feature = &generator.inputs[0].1;
    let choices = vec!["workouts".to_string()];
    assert!(!feature.is_new("Workouts", &choices));
    assert!(!feature.is_new("workouts", &choices));
    assert!(feature.is_new("projects", &choices));
}

#[test]
fn allow_new_given_empty_is_missing() {
    let stop = stopped(crud_feature(CRUD_TOML, ""));
    assert_eq!(input_stop_text(&stop), "Feature is missing");
}

#[test]
fn a_required_input_given_empty_is_missing_even_with_a_default() {
    use spellbook::domain::plan::PlanStop;

    let (_outer, root) = named_project_in("sisyphus");
    match PlanRig::new(&root).plan("named", &[("app", ""), ("model", "task")]) {
        Err(PlanStop::Input(stop)) => assert_eq!(input_stop_text(&stop), "The app is missing"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_optional_input_given_empty_stays_empty_over_its_default() {
    let optional = NAMED_TOML.replace(
        "prompt  = \"The title\"\n",
        "prompt  = \"The title\"\noptional = true\n",
    );
    let (_outer, root) = named_project_in("sisyphus");
    write_generator(&root, "named", &optional, &[]);
    let inputs = PlanRig::new(&root)
        .plan("named", &[("title", ""), ("model", "task")])
        .unwrap()
        .inputs;
    assert_eq!(inputs["title"], "");
}

#[test]
fn a_query_enum_default_is_checked_against_the_choices() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/kitchen/models/__init__.py", "");
    write_generator(
        dir.path(),
        "command",
        &COMMAND_TOML.replace(
            "prompt = \"The service it belongs to\"",
            "prompt = \"The service it belongs to\"\ndefault = \"cellar\"",
        ),
        &[],
    );
    let (generator, view) = command_in(dir.path());
    match stopped(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("command", "x")]),
    )) {
        InputStop::NotAChoice { given, choices, .. } => {
            assert_eq!(given, "cellar");
            assert_eq!(choices, ["booking", "kitchen"]);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_optional_enum_given_empty_stays_empty_over_its_default() {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "kinded",
        &KINDED_TOML.replace(
            "default = \"command\"\n",
            "default = \"command\"\noptional = true\n",
        ),
        &[],
    );
    let (project, view) = project_with_vendored_grammars(dir.path());
    let generator = generator_named(&project, "kinded").unwrap().unwrap();
    let values = ready(resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("thing", "x"), ("kind", "")]),
    ));
    assert_eq!(values.get("kind"), Some(""));
}

#[test]
fn without_allow_new_a_new_name_is_refused() {
    let strict = CRUD_TOML.replace("allow_new = true\n", "");
    let stop = stopped(crud_feature(&strict, "projects"));
    assert_eq!(
        input_stop_text(&stop),
        "feature: \"projects\" is not one of: workouts"
    );
}

/// A starter that names its feature after its model, as `aggregate` names it after its root.
const STARTER_TOML: &str = r#"name     = "Starter"
language = "python"

[inputs.model]
type   = "ident"
prompt = "The model"

[inputs.feature]
type      = "enum"
one_of    = "features"
allow_new = true
label     = "Feature"
default   = "{= model|plural =}"

[query.features]
glob  = "src/f/*/routes.py"
value = "parent folder"

[[edits]]
create = "src/f/{= feature|snake =}/{= model|snake =}.py"
text   = "import os\n"
"#;

/// A generator's inputs resolved with only these given, over bistro with one feature
/// (`workouts`).
fn resolved_with_one_feature(toml: &str, pairs: &[(&str, &str)]) -> Resolved {
    let dir = bistro_with_crud(CRUD_TOML);
    write_generator(dir.path(), "starter", toml, &[]);
    let (project, view) = project_with_vendored_grammars(dir.path());
    let generator = generator_named(&project, "starter").unwrap().unwrap();
    resolve_inputs(&sources(&view), &generator, &given(pairs))
}

#[test]
fn a_default_wins_over_the_only_choice_of_a_menu_that_takes_new_names() {
    let values = ready(resolved_with_one_feature(
        STARTER_TOML,
        &[("model", "exercise")],
    ));
    assert_eq!(values.get("feature"), Some("exercises"));
}

#[test]
fn a_menu_that_takes_new_names_never_takes_its_only_choice_unasked() {
    let without_default = STARTER_TOML.replace("default   = \"{= model|plural =}\"\n", "");
    let stop = stopped(resolved_with_one_feature(
        &without_default,
        &[("model", "exercise")],
    ));
    assert_eq!(input_stop_text(&stop), "Feature is missing");
    assert_eq!(stop.choices(), ["workouts"]);
}

#[test]
fn first_use_creates_the_folder_the_own_edits_insert_into() {
    let dir = bistro_with_crud(CRUD_TOML);
    let plan = PlanRig::new(dir.path())
        .plan("crud", &[("feature", "x"), ("model", "set")])
        .unwrap();
    let files: Vec<(&str, &str)> = plan
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.text.as_str()))
        .filter(|(path, _)| path.starts_with("src/f/"))
        .collect();
    assert_eq!(files, [("src/f/x/routes.py", "import os\nimport set\n")]);
    assert_eq!(
        plan.new_files()
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["src/f/x/routes.py"]
    );
}

#[test]
fn a_hole_a_first_use_leaves_moves_down_with_the_lines_the_own_edits_insert_above_it() {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "feature",
        "name = \"Feature\"\nlanguage = \"python\"\n[inputs.feature]\ntype = \"ident\"\nprompt = \"The feature\"\n[[edits]]\ncreate = \"src/f/{= feature|snake =}/routes.py\"\ntemplate = \"routes.py.dt\"\n",
        &[(
            "routes.py.dt",
            "import os\n\nVALUE = {= ? value: ident | the value =}\n",
        )],
    );
    write_generator(dir.path(), "crud", CRUD_TOML, &[]);
    let plan = PlanRig::new(dir.path())
        .plan("crud", &[("feature", "projects"), ("model", "set")])
        .unwrap();
    let routes = plan
        .files
        .iter()
        .find(|file| file.path == "src/f/projects/routes.py")
        .unwrap();
    assert_eq!(routes.text, "import os\nimport set\n\nVALUE = todo_value\n");
    let places: Vec<u32> = plan.holes[0]
        .places
        .iter()
        .map(|place| place.line)
        .collect();
    assert_eq!(places, [4]);
}

#[test]
fn use_is_skipped_when_its_path_exists() {
    let dir = bistro_with_crud(CRUD_TOML);
    let plan = PlanRig::new(dir.path())
        .plan("crud", &[("feature", "workouts"), ("model", "set")])
        .unwrap();
    let paths: Vec<(&str, String)> = plan
        .files
        .iter()
        .map(|file| (file.path.as_str(), format!("{:?}", file.status)))
        .filter(|(path, _)| path.starts_with("src/f/"))
        .collect();
    assert_eq!(paths, [("src/f/workouts/routes.py", "Changed".to_string())]);
}

// ---- Window slice 1, task 5: a list part may require an existing target ----

/// `listing` whose `target` part, for a `ref`, must name a model of the booking service.
fn listing_with_must_exist() -> tempfile::TempDir {
    let dir = bistro_with_listing();
    let toml = LISTING_TOML.replacen(
        "prompt  = \"The fields, name:kind (price:int,notes:text?)\"\n",
        "prompt  = \"The fields, name:kind (price:int,notes:text?)\"\n\n\
         [inputs.fields.parts.target]\n\
         must_exist = { query = \"tables\", made_by = \"crud\", when = { kind = \"ref\" } }\n\n\
         [query.tables]\n\
         glob    = \"src/bistro/booking/models/*.py\"\n\
         exclude = [\"src/bistro/booking/models/__init__.py\"]\n\
         value   = \"stem\"\n",
        1,
    );
    write_generator(
        dir.path(),
        "listing",
        &toml,
        &[("listing.py.dt", LISTING_PY)],
    );
    dir
}

fn plan_listing(
    fields: &str,
) -> Result<spellbook::domain::plan::Plan, spellbook::domain::plan::PlanStop> {
    let dir = listing_with_must_exist();
    PlanRig::new(dir.path()).plan("listing", &[("model", "set"), ("fields", fields)])
}

#[test]
fn reference_to_a_missing_table_stops_the_plan() {
    use spellbook::domain::plan::PlanStop;

    match plan_listing("name:text,exercise:ref:exercises") {
        Err(PlanStop::Input(stop)) => assert_eq!(
            input_stop_text(&stop),
            "\"exercises\" does not exist yet: make it first with crud."
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn reference_to_an_existing_table_plans() {
    assert!(plan_listing("name:text,booking:ref:booking").is_ok());
}

#[test]
fn reference_to_an_existing_table_in_another_case_plans() {
    assert!(plan_listing("name:text,booking:ref:Booking").is_ok());
}

#[test]
fn must_exist_skips_items_its_when_does_not_match() {
    assert!(plan_listing("name:text:unique,count:int").is_ok());
}

// ---- a folder the plan creates counts as existing ----

const NESTED_CRUD_TOML: &str = r#"name     = "Crud"
language = "python"

[inputs.feature]
type   = "ident"
prompt = "The feature"

[inputs.model]
type   = "ident"
prompt = "The model"

[[uses]]
generator = "feature"
with      = { feature = "{= feature =}" }
first     = true

[[uses]]
generator = "model"
with      = { feature = "{= feature =}", model = "{= model =}" }
"#;

const NESTED_MODEL_TOML: &str = r#"name     = "Model"
language = "python"

[inputs.feature]
type   = "ident"
prompt = "The feature"

[inputs.model]
type   = "ident"
prompt = "The model"

[[uses]]
generator = "feature"
with      = { feature = "{= feature =}" }
unless    = { exists = "src/f/{= feature|snake =}" }
first     = true

[[edits]]
create = "src/f/{= feature|snake =}/{= model|snake =}.py"
text   = "x = 1\n"
"#;

#[test]
fn a_folder_only_the_plan_creates_counts_as_existing_in_a_nested_use() {
    use spellbook::domain::plan::plan_stop_text;

    let dir = bistro_project();
    write_generator(dir.path(), "feature", FEATURE_TOML, &[]);
    write_generator(dir.path(), "model", NESTED_MODEL_TOML, &[]);
    write_generator(dir.path(), "crud", NESTED_CRUD_TOML, &[]);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan("crud", &[("feature", "projects"), ("model", "task")])
        .unwrap_or_else(|stop| panic!("{}", plan_stop_text(&stop)));
    let paths: Vec<&str> = plan.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(
        paths,
        ["src/f/projects/routes.py", "src/f/projects/task.py"]
    );
}

#[test]
fn a_planned_folder_matches_whole_path_segments_only() {
    use sorcerer_core::ports::view::CodebaseView;
    use spellbook::usecases::planned_view::PlannedView;
    use std::collections::BTreeMap;
    use std::path::Path;

    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    let planned = BTreeMap::from([("src/f/xy/a.rs".to_string(), String::new())]);
    let view = PlannedView::new(&rig.view, planned);
    assert!(view.exists(Path::new("src/f/xy")));
    assert!(view.exists(Path::new("src/f")));
    assert!(!view.exists(Path::new("src/f/x")));
    assert!(!view.exists(Path::new("src/f/xy/a")));
}

// ---- Slice 1.1: word flags, applies_when and plain problems ----

/// The `table` generator's inputs resolved over bistro with these fields.
fn fields_values(fields: &str) -> Resolved {
    let dir = bistro_with_fields();
    let (project, view) = project_with_vendored_grammars(dir.path());
    let generator = generator_named(&project, "table").unwrap().unwrap();
    resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("model", "task"), ("fields", fields)]),
    )
}

/// The sentence the plan stops with for these fields.
fn fields_problem(fields: &str) -> String {
    input_stop_text(&stopped(fields_values(fields)))
}

#[test]
fn word_flags_read_in_any_order_with_the_question_mark() {
    let values = ready(fields_values(
        "title:text:unique,count:int:unique?,owner:ref:booking?,notes:text",
    ));
    let items = items_of(&values, "fields");
    let flag = |at: usize, name: &str| part(&items[at], name);
    assert_eq!(flag(0, "unique"), Datum::Flag(true));
    assert_eq!(flag(0, "optional"), Datum::Flag(false));
    assert_eq!(
        (flag(1, "unique"), flag(1, "optional")),
        (Datum::Flag(true), Datum::Flag(true))
    );
    assert_eq!(part(&items[2], "target"), Datum::Text("booking".into()));
    assert_eq!(
        (flag(2, "unique"), flag(2, "optional")),
        (Datum::Flag(false), Datum::Flag(true))
    );
    assert_eq!(flag(3, "unique"), Datum::Flag(false));
}

#[test]
fn a_template_reads_a_word_flag() {
    let dir = bistro_with_fields();
    let plan = PlanRig::new(dir.path())
        .plan(
            "table",
            &[("model", "task"), ("fields", "title:text:unique,due:int?")],
        )
        .unwrap();
    assert_eq!(
        plan.files[0].text,
        "class Task:\n    title: str  # unique\n    due: int | None\n"
    );
}

#[test]
fn a_kind_left_out_asks_for_one() {
    assert_eq!(fields_problem("date"), "Choose a kind for \"date\".");
    assert_eq!(fields_problem("date:"), "Choose a kind for \"date\".");
}

#[test]
fn an_unknown_kind_lists_the_kinds_by_their_labels() {
    assert_eq!(
        fields_problem("title:text,due:dat"),
        "\"dat\" is not a kind: choose bool, int, reference or text."
    );
}

#[test]
fn a_reference_without_a_target_asks_what_it_points_to() {
    assert_eq!(
        fields_problem("project:ref"),
        "Choose what \"project\" points to."
    );
}

#[test]
fn a_target_that_does_not_exist_names_the_generator_that_makes_it() {
    assert_eq!(
        fields_problem("owner:ref:people"),
        "\"people\" does not exist yet: make it first with crud."
    );
}

#[test]
fn a_part_that_does_not_apply_is_a_problem() {
    assert_eq!(
        fields_problem("title:text:projects"),
        "\"title\" is text, so it points to nothing: clear \"projects\"."
    );
}

#[test]
fn a_flag_that_does_not_apply_is_a_problem() {
    assert_eq!(
        fields_problem("done:bool:unique"),
        "\"done\" is bool, so it cannot be unique: clear Unique."
    );
    assert_eq!(
        fields_problem("owner:ref:booking:unique"),
        "\"owner\" is reference, so it cannot be unique: clear Unique."
    );
}

#[test]
fn a_name_that_is_not_a_name_says_what_a_name_is() {
    assert_eq!(
        fields_problem("My Field!:text"),
        "\"My Field!\" is not a name: use letters, digits and _."
    );
}

#[test]
fn the_plan_stops_with_the_first_items_problem() {
    assert_eq!(
        fields_problem("owner:ref:people,due:dat"),
        "\"people\" does not exist yet: make it first with crud."
    );
}

#[test]
fn a_part_that_does_not_apply_is_not_required() {
    ready(fields_values("title:text,done:bool"));
}

/// The sentence the plan stops with for these fields when `target` has no label: its name is
/// no verb, so the sentences do not read it as one.
fn unlabelled_target_problem(fields: &str) -> String {
    let dir = bistro_with_fields();
    let toml = FIELDS_TOML.replace("label        = \"Points to\"\n", "");
    write_generator(dir.path(), "table", &toml, &[("table.py.dt", TABLE_PY)]);
    let (project, view) = project_with_vendored_grammars(dir.path());
    let generator = generator_named(&project, "table").unwrap().unwrap();
    let resolved = resolve_inputs(
        &sources(&view),
        &generator,
        &given(&[("model", "task"), ("fields", fields)]),
    );
    input_stop_text(&stopped(resolved))
}

#[test]
fn an_unlabelled_typed_part_is_asked_for_by_its_name() {
    assert_eq!(
        unlabelled_target_problem("owner:ref"),
        "Choose a target for \"owner\"."
    );
    assert_eq!(
        unlabelled_target_problem("title:text:booking"),
        "\"title\" is text, so it has no target: clear \"booking\"."
    );
}

// ---- `except` on a menu part ----

/// bistro with the `table` generator whose `kind` menu leaves out `ref`.
fn bistro_with_kinds_except_ref() -> tempfile::TempDir {
    let dir = bistro_with_fields();
    let toml = FIELDS_TOML.replace(
        "label = \"Kind\"\n",
        "label = \"Kind\"\nexcept = [\"ref\"]\n",
    );
    write_generator(dir.path(), "table", &toml, &[("table.py.dt", TABLE_PY)]);
    dir
}

#[test]
fn except_leaves_a_kind_out_of_the_menu_and_refuses_it() {
    use spellbook::usecases::describe_form::{Control, PartControl, describe_form};

    let dir = bistro_with_kinds_except_ref();
    let (project, view) = project_with_vendored_grammars(dir.path());
    let generator = generator_named(&project, "table").unwrap().unwrap();
    let with_fields = |fields: &str| given(&[("model", "task"), ("fields", fields)]);
    let stop = stopped(resolve_inputs(
        &sources(&view),
        &generator,
        &with_fields("title:text,owner:ref:booking"),
    ));
    assert_eq!(
        input_stop_text(&stop),
        "\"ref\" is not a kind: choose bool, int or text."
    );
    ready(resolve_inputs(
        &sources(&view),
        &generator,
        &with_fields("title:text"),
    ));

    let form = describe_form(
        &sources(&view),
        &generator,
        &with_fields("title:text"),
        None,
    );
    let Control::Rows { parts, .. } = &form.inputs[1].control else {
        panic!("fields is not rows")
    };
    let PartControl::Menu { choices } = &parts[1].control else {
        panic!("kind is not a menu")
    };
    let values: Vec<&str> = choices.iter().map(|choice| choice.value.as_str()).collect();
    assert_eq!(values, ["bool", "int", "text"]);
}

#[test]
fn except_naming_no_key_is_refused_at_load() {
    let dir = bistro_with_fields();
    let toml = FIELDS_TOML.replace(
        "label = \"Kind\"\n",
        "label = \"Kind\"\nexcept = [\"rf\"]\n",
    );
    write_generator(dir.path(), "table", &toml, &[("table.py.dt", TABLE_PY)]);
    let project = vendored_project(dir.path());
    let problem = generator_named(&project, "table").unwrap().unwrap_err();
    assert_eq!(
        problem.why,
        "[inputs.fields.parts.kind] except: \"rf\" is not a row of [kinds], which part kind takes"
    );

    let toml = FIELDS_TOML.replace(
        "label = \"Name\"\n",
        "label = \"Name\"\nexcept = [\"ref\"]\n",
    );
    write_generator(dir.path(), "table", &toml, &[("table.py.dt", TABLE_PY)]);
    let problem = generator_named(&project, "table").unwrap().unwrap_err();
    assert_eq!(
        problem.why,
        "[inputs.fields.parts.name] except: only a part keys_of ties to a table has a menu to leave keys out of"
    );
}

#[test]
fn placeholder_carries_the_guide_path() {
    let dir = bistro_project();
    command_with_guide(dir.path(), true);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "command",
            &[
                ("app", "bistro"),
                ("service", "booking"),
                ("command", "cancel_table"),
            ],
        )
        .unwrap();
    let main = plan
        .files
        .iter()
        .find(|file| file.path.ends_with("cancel_table.py"))
        .unwrap();
    assert!(
        main.text.contains(
            "raise NotImplementedError(\"hole handle: its first case, from the test file beside it \
             (guide: .sorcerer/spellbook/generators/command/guidance/handling.md)\")"
        ),
        "{}",
        main.text
    );
    let handle = plan
        .holes
        .iter()
        .find(|hole| hole.name == "handle")
        .unwrap();
    assert_eq!(handle.guide.as_deref(), Some(HANDLING_GUIDE));
    assert_eq!(
        handle.instruction,
        "its first case, from the test file beside it"
    );
}

// ---- tick boxes over the model (`picks`), one file per pick (`each`), `when_input`, `asked_when` ----

/// The paths a plan creates, records left out, in plan order.
fn created(plan: &spellbook::domain::plan::Plan) -> Vec<String> {
    use spellbook::domain::plan::FileStatus;
    plan.files
        .iter()
        .filter(|file| file.status == FileStatus::New && file.record_of.is_none())
        .map(|file| file.path.clone())
        .collect()
}

fn verbs_plan_stop(rig: &PlanRig, inputs: &[(&str, &str)]) -> String {
    match rig.plan("verbs", inputs) {
        Ok(plan) => panic!("planned {:?}", created(&plan)),
        Err(stop) => spellbook::domain::plan::plan_stop_text(&stop),
    }
}

#[test]
fn picks_offers_methods_without_a_file() {
    let dir = model_project_with_verbs();
    write_file(dir.path(), "verbs/workouts/add_entry.txt", "made by hand\n");
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("verbs", &[("root", "Workout")]).unwrap();
    assert_eq!(
        plan.inputs["methods"], "log_set",
        "add_entry is made, edit is never offered"
    );
    assert_eq!(
        created(&plan),
        [
            "verbs/workouts/find.txt",
            "verbs/workouts/create.txt",
            "verbs/workouts/log_set.txt"
        ]
    );
}

#[test]
fn picks_default_ticks_all_but_left_out() {
    let dir = model_project_with_verbs();
    write_file(
        dir.path(),
        WORKOUT_RECORD_PATH,
        &workout_record_with("[choices.methods]\nleft_out = [\"add_entry\"]\n"),
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("verbs", &[("root", "Workout")]).unwrap();
    assert_eq!(plan.inputs["methods"], "log_set");
    let plan = rig
        .plan(
            "verbs",
            &[("root", "Workout"), ("methods", "add_entry,log_set")],
        )
        .unwrap();
    assert!(created(&plan).contains(&"verbs/workouts/add_entry.txt".to_string()));
}

#[test]
fn each_writes_one_file_per_ticked_item() {
    let dir = model_project_with_verbs();
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "verbs",
            &[("root", "Workout"), ("methods", "log_set, add_entry")],
        )
        .unwrap();
    let text_of = |path: &str| {
        plan.files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("no {path}"))
            .text
            .clone()
    };
    assert_eq!(
        text_of("verbs/workouts/add_entry.txt"),
        "add_entry(exercise) NoSuchEntry BadReps\n"
    );
    assert_eq!(
        text_of("verbs/workouts/log_set.txt"),
        "log_set(entry, reps, weight) NoSuchEntry BadReps\n"
    );
    let order = created(&plan);
    assert_eq!(
        order[2..],
        ["verbs/workouts/add_entry.txt", "verbs/workouts/log_set.txt"],
        "in the model's order, not the order ticked"
    );

    let plan = rig
        .plan("verbs", &[("root", "Workout"), ("methods", "")])
        .unwrap();
    assert_eq!(
        created(&plan),
        ["verbs/workouts/find.txt", "verbs/workouts/create.txt"]
    );
}

#[test]
fn when_input_skips_the_edit() {
    let dir = model_project_with_verbs();
    write_file(dir.path(), EXERCISE_PATH, &exercise_with_new());
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "verbs",
            &[("root", "Exercise"), ("writes", "any-signed-in")],
        )
        .unwrap();
    assert!(created(&plan).contains(&"verbs/exercises/create.txt".to_string()));
    let plan = rig
        .plan("verbs", &[("root", "Exercise"), ("writes", "read-only")])
        .unwrap();
    assert_eq!(
        created(&plan),
        ["verbs/exercises/find.txt", "verbs/exercises/rename.txt"]
    );

    write_file(dir.path(), EXERCISE_PATH, EXERCISE_RS);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "verbs",
            &[("root", "Exercise"), ("writes", "any-signed-in")],
        )
        .unwrap();
    assert!(
        !created(&plan).contains(&"verbs/exercises/create.txt".to_string()),
        "no constructor, no create"
    );
}

#[test]
fn asked_when_false_leaves_the_input_out_of_the_form_and_empty() {
    use spellbook::usecases::describe_form::describe_form;

    let dir = model_project_with_verbs();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("verbs", &[("root", "Workout")]).unwrap();
    assert_eq!(
        plan.inputs["writes"], "",
        "an owned root is changed by its owner only"
    );
    assert!(created(&plan).contains(&"verbs/workouts/create.txt".to_string()));

    let sources = InputSources::new(&rig.view, &rig.shapes, &rig.records);
    let generator = rig.generator("verbs");
    let names = |root: &str| -> Vec<String> {
        describe_form(&sources, &generator, &given(&[("root", root)]), None)
            .inputs
            .into_iter()
            .map(|input| input.name)
            .collect()
    };
    assert_eq!(names("Workout"), ["root", "methods"]);
    assert_eq!(names("Exercise"), ["root", "writes", "methods"]);
    let plan = rig.plan("verbs", &[("root", "Exercise")]).unwrap();
    assert_eq!(plan.inputs["writes"], "any-signed-in");
}

#[test]
fn unknown_pick_is_refused_naming_the_items() {
    let dir = model_project_with_verbs();
    let rig = PlanRig::new(dir.path());
    assert_eq!(
        verbs_plan_stop(
            &rig,
            &[("root", "Workout"), ("methods", "add_entry,rename")]
        ),
        "methods: \"rename\" is not one of: add_entry, log_set"
    );
    assert_eq!(
        verbs_plan_stop(&rig, &[("root", "Workout"), ("methods", "edit")]),
        "methods: \"edit\" is not one of: add_entry, log_set"
    );
}

// ---- a hole named after an `each` item ----

#[test]
fn each_hole_name_and_instruction_use_the_item() {
    let dir = model_project_with_refuse(REFUSE_RS);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "refuse",
            &[("root", "Workout"), ("methods", "add_entry,log_set")],
        )
        .unwrap();
    let hole = |name: &str| {
        plan.holes
            .iter()
            .find(|hole| hole.name == name)
            .unwrap_or_else(|| panic!("no hole {name}: {:?}", plan.holes))
    };
    let log_set = hole("refuse_log_set");
    assert_eq!(log_set.kind, "block");
    assert_eq!(
        log_set.instruction,
        "set up a saved Workout and the input for which log_set refuses with NoSuchEntry BadReps"
    );
    assert_eq!(log_set.places.len(), 1);
    assert_eq!(log_set.places[0].file, "refuse/workouts/log_set.rs");
    assert!(
        log_set
            .guide
            .as_deref()
            .unwrap_or_default()
            .ends_with("guidance/refusals.md"),
        "[holes.\"refuse_{{= item|snake =}}\"] names its guide: {:?}",
        log_set.guide
    );
    assert_eq!(
        hole("refuse_add_entry").places[0].file,
        "refuse/workouts/add_entry.rs"
    );
    let text = &plan
        .files
        .iter()
        .find(|file| file.path == "refuse/workouts/log_set.rs")
        .unwrap()
        .text;
    assert!(
        text.contains("todo!(\"hole refuse_log_set: set up a saved Workout"),
        "{text}"
    );
}

#[test]
fn same_named_holes_in_each_files_stay_separate() {
    let dir = model_project_with_refuse(REFUSE_RS);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "refuse",
            &[("root", "Workout"), ("methods", "add_entry,log_set")],
        )
        .unwrap();
    let setups: Vec<&str> = plan
        .holes
        .iter()
        .filter(|hole| hole.name == "setup")
        .map(|hole| {
            assert_eq!(hole.places.len(), 1, "one place each");
            hole.places[0].file.as_str()
        })
        .collect();
    assert_eq!(
        setups,
        ["refuse/workouts/add_entry.rs", "refuse/workouts/log_set.rs"]
    );
}

// ---- review fixes: each paths, hole scope, plain names ----

#[test]
fn two_items_writing_one_path_stop_the_plan_naming_both() {
    let dir = model_project_with_verbs();
    let text = WORKOUT_RS.replace(
        "    pub fn total_sets",
        "    pub fn logSet(&mut self, reps: u32) {}\n\n    pub fn total_sets",
    );
    write_file(dir.path(), "src/features/workouts/domain/workout.rs", &text);
    let rig = PlanRig::new(dir.path());
    assert_eq!(
        verbs_plan_stop(&rig, &[("root", "Workout"), ("methods", "log_set,logSet")]),
        "methods: log_set and logSet both write verbs/workouts/log_set.txt"
    );
}

#[test]
fn each_holes_stay_apart_however_the_path_is_written() {
    let dir = model_project_with_refuse(REFUSE_RS);
    let toml = REFUSE_TOML.replace(
        "create   = \"refuse/{= root_feature =}/{= item|snake =}.rs\"",
        "create   = \"./refuse/{= root_feature =}/{= item|snake =}.rs\"",
    );
    write_generator(dir.path(), "refuse", &toml, &[("refuse.rs.dt", REFUSE_RS)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "refuse",
            &[("root", "Workout"), ("methods", "add_entry,log_set")],
        )
        .unwrap();
    let setups = plan
        .holes
        .iter()
        .filter(|hole| hole.name == "setup")
        .count();
    assert_eq!(setups, 2);
}

#[test]
fn a_hole_in_another_file_never_joins_an_each_files_hole() {
    let dir = model_project_with_refuse(REFUSE_RS);
    let toml = format!(
        "{REFUSE_TOML}\n[[edits]]\ncreate   = \"refuse/after.rs\"\ntemplate = \"after.rs.dt\"\n"
    );
    write_generator(
        dir.path(),
        "refuse",
        &toml,
        &[
            ("refuse.rs.dt", REFUSE_RS),
            (
                "after.rs.dt",
                "fn after() {\n    {= ? setup: block | anything else =}\n}\n",
            ),
        ],
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "refuse",
            &[("root", "Workout"), ("methods", "add_entry,log_set")],
        )
        .unwrap();
    let places: Vec<Vec<&str>> = plan
        .holes
        .iter()
        .filter(|hole| hole.name == "setup")
        .map(|hole| {
            hole.places
                .iter()
                .map(|place| place.file.as_str())
                .collect()
        })
        .collect();
    assert_eq!(
        places,
        [
            vec!["refuse/workouts/add_entry.rs"],
            vec!["refuse/workouts/log_set.rs"],
            vec!["refuse/after.rs"]
        ]
    );
}

#[test]
fn a_filled_hole_name_must_be_a_name() {
    let template = REFUSE_RS.replace("refuse_{= item|snake =}:", "refuse_{= item.returns =}:");
    let dir = model_project_with_refuse(&template);
    let rig = PlanRig::new(dir.path());
    let stop = match rig.plan("refuse", &[("root", "Workout"), ("methods", "log_set")]) {
        Ok(_) => panic!("planned"),
        Err(stop) => spellbook::domain::plan::plan_stop_text(&stop),
    };
    assert!(
        stop.ends_with(
            "the hole name refuse_Result<(), WorkoutError> is not a name: once filled, a hole's name is letters, digits, _ and -"
        ),
        "{stop}"
    );
}

#[test]
fn a_value_given_for_an_input_not_asked_stops() {
    let dir = model_project_with_verbs();
    let rig = PlanRig::new(dir.path());
    assert_eq!(
        verbs_plan_stop(&rig, &[("root", "Workout"), ("writes", "read-only")]),
        "writes is not asked here (it is asked when root_shared is true)"
    );
}

#[test]
fn ticking_a_made_item_says_it_is_made() {
    let dir = model_project_with_verbs();
    write_file(dir.path(), "verbs/workouts/log_set.txt", "made\n");
    let rig = PlanRig::new(dir.path());
    assert_eq!(
        verbs_plan_stop(&rig, &[("root", "Workout"), ("methods", "log_set")]),
        "methods: \"log_set\" is made already"
    );
}
