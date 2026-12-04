# Lackey's corpus for continuing a task and answers typed elsewhere

The eval (`crates/lackey/tests/continuing_eval.rs`) builds each case's Jev question with the
shipped wording (`continues_question`, `answers_question` in `crates/lackey/src/domain/continuing.rs`),
replays Jev's answer from `jev/` and reads it at the cut (`CONTINUES_CUT`, `ANSWERS_CUT`). It
costs nothing and runs in CI.

| path | what it is |
|---|---|
| `cases.toml` | 12 cases, one question each, labelled `yes` or `no` by the author |
| `jev/<key>.json` | Jev's recorded answers, one per question, by `question_key` |

**Not recorded yet.** No case has a recording: recording calls the live Jev, which no test
does. Until it is recorded the eval only checks that every case builds its question, and says
how many it could not score. To record, by hand: `LACKEY_RECORD=jev cargo test -p
sorcerer-lackey --test continuing_eval -- --nocapture` with `JEV_API_KEY` set (refused when
`CI` is set; a fraction of a cent), then set `PASSING` in the eval from the score it prints.
