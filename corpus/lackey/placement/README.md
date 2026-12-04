# Lackey's placement corpus

The eval (`crates/lackey/tests/placement_eval.rs`) asks each case's placement question
(`placement_question`, `crates/lackey/src/domain/placement.rs`) and each final text's
(`final_text_question`, `final_text.rs`) with Jev's answers replayed from `jev/`, decides as the
server does (inline at `INLINE_CUT` or more), and checks `corpus.toml`'s passing scores. It
costs nothing and runs in CI. A question with no recording is counted as not recorded and
scores nothing.

| path | what it is |
|---|---|
| `cases.toml` | 23 replies (`[[case]]`): answers to saved questions, a task's reports, and a task's questions, quick ones and open ones; each with what was asked, where (`asked_in`), its file (`around`: the whole file, as lackey sends it, the asking line marked `> `; each case's file is short and written for the corpus, so there is nothing to regenerate from code), and its `label` (`inline` or `buffer`). 6 final texts (`[[final_text]]`), each with what the turn already told the person and its `label` (`question`, `report`, `nothing`) |
| `jev/<key>.json` | Jev's recorded answers, one per question, by `question_key` (none yet) |
| `corpus.toml` | the passing scores, 0 until the first recording |

## Running it

- `cargo test -p sorcerer-lackey --test placement_eval -- --nocapture` prints the score and
  every case placed against its label; `LACKEY_EVAL_VERBOSE=1` prints every case with Jev's
  inline likelihood.
- `LACKEY_RECORD=jev` (with `JEV_API_KEY`) asks the live Jev what has no recording and writes
  it under `jev/`: under a cent for the corpus, run by hand, refused when `CI` is set. After
  changing a question's wording or context, delete `jev/` and record again.
- After a recording, set `passing_scores` from the table (as the triage corpus does), and move
  `INLINE_CUT` if the inline likelihoods printed with `LACKEY_EVAL_VERBOSE=1` split the labels
  better elsewhere. The overrule actions' lines in a project's `labels.jsonl` (`put-inline`,
  `move-to-note`) are where new cases come from.
