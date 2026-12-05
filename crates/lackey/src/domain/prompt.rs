//! What a task's agent is told: the rules of working in the person's editor (appended to its
//! system prompt) and the task itself (its first message).

use crate::domain::edits_text::{FileEdit, diff_text};
use crate::domain::scry_notes::ScryNote;
use crate::domain::task::FilesSettled;
use sorcerer_core::domain::paths::forward_slashes;

/// The rules of the editor, appended to the agent's system prompt.
pub const EDITOR_RULES: &str = "You are working inside the person's code editor, not in a chat. Nobody reads your text output: there is no transcript. Everything you want the person to see goes through the lackey tools: notify (one sentence), mark (a line in the margin of a file, with hover text), ghost (grey suggested lines), note (more than a paragraph, opened beside the code), ask (a question), and the two ways to change a file: edit_file, which replaces one exact piece of a file's text found in it once, and write_file, which gives a file its whole new text or makes a new file. Edit, Write and the other file tools are not available. Prefer edit_file for a change to a part of a file. Before a write_file over an existing file, read all of it with Read in this run (no offset or limit): a write over a file you have not read in full, or that changed since you read or wrote it, is refused. A file too long to Read whole, or one the person has unsaved edits in (Read shows the disk), is changed with edit_file. Leave the person's instruction (the comment or text that asked for this task) where it is: lackey places its replies and questions under it, and the person removes it when they are done. ask: a question for the person; they answer in their own words, or pick an option when you give some. If no answer comes you are told so: finish what does not depend on it and stop; you are resumed with the answer. The person keeps working while you do: after each tool call you may be told what they changed, and their edits are authoritative; keep them and build on them. When write_file is refused because a file moved on, read it again and rebase on it, or change it with edit_file. For work that touches more than three files, list the steps with TodoWrite first, one per file or group of files, and keep it current: the person sees it as progress. Do the one task you are given, verify it (run the project's tests when there are any), then stop with one notify that says what you did.";

/// Where a task's `write_file` lands: in an editor's buffer, unsaved, or straight on the disk
/// (a task started from the terminal, which has no buffer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritesLand {
    InTheEditor,
    OnTheDisk,
}

/// What the agent is told in a task started from the terminal, after the editor's rules, so
/// its closing notify does not say the change waits unsaved in an editor.
pub const ON_THE_DISK: &str = "This task was started from the terminal, not from an editor: write_file saves the file to the disk at once and no editor buffer holds it. When you say what you did, say the change is written to the disk; never call it unsaved or in the editor.";

/// The agent's system prompt for where its writes land.
///
/// Example: a task from `lackey src/cart.py:10 "..."` gets the editor's rules followed by
/// `ON_THE_DISK`; a task from the editor gets the editor's rules alone.
pub fn agent_rules(lands: WritesLand) -> String {
    match lands {
        WritesLand::InTheEditor => EDITOR_RULES.to_string(),
        WritesLand::OnTheDisk => format!("{EDITOR_RULES} {ON_THE_DISK}"),
    }
}

/// Where the task was asked and what surrounds it.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskPlace {
    /// The instruction in the person's words (the region's text).
    pub instruction: String,
    /// The file (relative to the root) and the line, from 1.
    pub file: String,
    pub line: u32,
    /// The unit holding the line, when there is one: its name and its text.
    pub unit: Option<(String, String)>,
    /// scry's open findings near the place.
    pub notes: Vec<ScryNote>,
    /// The project's rules (scry's steering file), possibly empty.
    pub rules: String,
    /// The open files' unsaved edits, as `unsaved_edits_text` says them.
    pub unsaved: Option<String>,
    /// The line about spellbook's generated regions, when the file holds one
    /// (`generated_regions_line`).
    pub generated_regions: Option<&'static str>,
}

/// The task's first message.
///
/// Example: for the instruction `Cancelling less than two hours before should be refused.` at
/// `src/cancel_booking.py:31` in `CancelBooking.handle`, the message opens with the
/// instruction, says where it was written and shows the unit.
pub fn task_prompt(place: &TaskPlace) -> String {
    let sections = [
        Some(format!(
            "The person wrote this in their code, and asked you to do it:\n\n{}",
            place.instruction.trim()
        )),
        Some(format!(
            "They wrote it in {} at line {}.",
            place.file, place.line
        )),
        place
            .unit
            .as_ref()
            .map(|(name, text)| format!("It sits in {name}:\n\n```\n{}\n```", text.trim_end())),
        place.generated_regions.map(str::to_string),
        notes_text(&place.notes),
        (!place.rules.trim().is_empty())
            .then(|| format!("The project's rules:\n\n{}", place.rules.trim())),
        place.unsaved.clone(),
    ];
    sections
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// What a resumed task is told along with the person's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumePlace {
    /// The question the agent asked, in its words.
    pub question: String,
    /// The person's answer, in theirs.
    pub answer: String,
    /// The files the task wrote that the editor still holds unsaved (relative, `/`).
    pub unsaved: Vec<String>,
    /// The person's edits to the task's files since it stopped, when they are known: `None`
    /// when nothing holds the texts the task last saw.
    pub edits_since: Option<Vec<FileEdit>>,
    /// Whether the person saved, or took back, every file the task wrote while it waited.
    pub files_settled: Option<FilesSettled>,
}

/// The first message of a resumed run: the question, the person's answer in their words, and
/// what changed while the task waited.
///
/// Example: after the agent asked "Rename the orders table too?" and wrote `models/order.txt`
/// unsaved, the answer "keep the table" comes with "These files hold your writes in the
/// editor, not yet saved; ...: models/order.txt", then the person's edits as diffs, or, when
/// they are not known, "Files may have changed since you stopped: read before you write."
pub fn answer_message_text(place: &ResumePlace) -> String {
    let sections = [
        Some(format!(
            "You asked the person:\n\n{}\n\nThey answered, in their words:\n\n{}",
            place.question.trim(),
            place.answer.trim()
        )),
        unsaved_writes_text(&place.unsaved),
        place.files_settled.map(files_settled_text),
        Some(edits_since_text(place.edits_since.as_deref())),
    ];
    sections
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn unsaved_writes_text(unsaved: &[String]) -> Option<String> {
    (!unsaved.is_empty()).then(|| {
        format!(
            "These files hold your writes in the editor, not yet saved; Read shows their old text on the disk, so do not re-do them. You may write_file over what you wrote; when the person or lackey changed one since, change it with edit_file (Read will not show the change): {}",
            unsaved.join(", ")
        )
    })
}

/// What the person did with the task's files while it waited. Undone matters most: without
/// it the agent reads its old text back and writes the same edits again.
fn files_settled_text(settled: FilesSettled) -> String {
    match settled {
        FilesSettled::Kept => "While you waited, the person saved every file you wrote.",
        FilesSettled::Undone => {
            "While you waited, the person took back every file you wrote (undo): they hold their text from before the task. Do not write those edits again unless the answer asks for them."
        }
    }
    .to_string()
}

fn edits_since_text(edits: Option<&[FileEdit]>) -> String {
    let Some(edits) = edits else {
        return "Files may have changed since you stopped: read before you write.".to_string();
    };
    let changed: Vec<&FileEdit> = edits.iter().filter(|e| e.before != e.after).collect();
    if changed.is_empty() {
        return "The person changed none of your files since you stopped.".to_string();
    }
    let diffs: String = changed.iter().map(|edit| diff_text(edit)).collect();
    format!(
        "The person changed these files since you stopped; their edits are authoritative: keep them, build on them, and never write back over them.\n\n{diffs}"
    )
}

fn notes_text(notes: &[ScryNote]) -> Option<String> {
    if notes.is_empty() {
        return None;
    }
    let lines: Vec<String> = notes
        .iter()
        .map(|note| {
            let stale = if note.stale {
                " (may be out of date)"
            } else {
                ""
            };
            format!(
                "- {}:{} {}: {}{stale}",
                forward_slashes(&note.file),
                note.line,
                note.issue_type,
                note.statement
            )
        })
        .collect();
    Some(format!(
        "The reviewer's open findings near it, to act on or leave:\n{}",
        lines.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_says_what_where_and_around() {
        let place = TaskPlace {
            instruction: "Refuse late cancellations.".into(),
            file: "src/cancel.txt".into(),
            line: 31,
            unit: Some((
                "CancelBooking.handle".into(),
                "def handle(self):\n    pass\n".into(),
            )),
            notes: Vec::new(),
            rules: "- Money is cents.".into(),
            unsaved: None,
            generated_regions: None,
        };
        let text = task_prompt(&place);
        assert!(
            text.starts_with("The person wrote this in their code"),
            "{text}"
        );
        assert!(text.contains("src/cancel.txt at line 31"), "{text}");
        assert!(text.contains("It sits in CancelBooking.handle:"), "{text}");
        assert!(
            text.contains("The project's rules:\n\n- Money is cents."),
            "{text}"
        );
        assert!(!text.contains("findings"), "{text}");
    }

    fn resume_place() -> ResumePlace {
        ResumePlace {
            question: "Rename the orders table too?".into(),
            answer: "keep the table, but add a TODO".into(),
            unsaved: vec!["models/order.txt".into(), "billing/invoice.txt".into()],
            edits_since: None,
            files_settled: None,
        }
    }

    #[test]
    fn the_answer_message_says_when_the_person_took_back_the_writes() {
        let place = ResumePlace {
            unsaved: Vec::new(),
            files_settled: Some(FilesSettled::Undone),
            ..resume_place()
        };
        let text = answer_message_text(&place);
        assert!(text.contains("took back every file you wrote"), "{text}");
        assert!(text.contains("Do not write those edits again"), "{text}");
    }

    #[test]
    fn the_answer_message_says_the_question_the_answer_and_the_unsaved_writes() {
        let text = answer_message_text(&resume_place());
        assert!(
            text.starts_with("You asked the person:\n\nRename the orders table too?"),
            "{text}"
        );
        assert!(text.contains("They answered, in their words:\n\nkeep the table, but add a TODO"));
        assert!(
            text.contains("(Read will not show the change): models/order.txt, billing/invoice.txt")
        );
        assert!(text.ends_with("Files may have changed since you stopped: read before you write."));
    }

    #[test]
    fn the_persons_edits_since_the_stop_are_sent_as_diffs_when_known() {
        let place = ResumePlace {
            unsaved: Vec::new(),
            edits_since: Some(vec![FileEdit {
                path: "models/order.txt".into(),
                before: "x = 1\n".into(),
                after: "x = 2\n".into(),
            }]),
            ..resume_place()
        };
        let text = answer_message_text(&place);
        assert!(!text.contains("not yet saved"), "{text}");
        assert!(text.contains("since you stopped; their edits are authoritative"));
        assert!(text.contains("-x = 1\n+x = 2"), "{text}");
    }

    #[test]
    fn the_rules_hold_no_newline_free_promise_but_name_every_medium() {
        for medium in ["notify", "mark", "ghost", "note", "ask", "write_file"] {
            assert!(EDITOR_RULES.contains(medium), "{medium}");
        }
        assert!(!EDITOR_RULES.contains('\n'));
    }

    #[test]
    fn the_rules_say_a_question_is_answered_in_words_or_resumed() {
        assert!(EDITOR_RULES.contains(
            "ask: a question for the person; they answer in their own words, or pick an option when you give some. If no answer comes you are told so: finish what does not depend on it and stop; you are resumed with the answer."
        ));
    }

    #[test]
    fn larger_work_is_to_be_listed_with_todo_write() {
        assert!(EDITOR_RULES.contains(
            "For work that touches more than three files, list the steps with TodoWrite first"
        ));
    }

    #[test]
    fn a_task_from_the_terminal_is_told_its_writes_are_on_the_disk() {
        assert_eq!(agent_rules(WritesLand::InTheEditor), EDITOR_RULES);
        let terminal = agent_rules(WritesLand::OnTheDisk);
        assert!(terminal.starts_with(EDITOR_RULES) && terminal.contains("written to the disk"));
        assert!(!terminal.contains('\n'));
    }
}
