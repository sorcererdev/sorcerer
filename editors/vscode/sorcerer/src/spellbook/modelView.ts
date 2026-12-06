// What spellbook read in an aggregate, as the text of a document (no editor code, so node's test
// runner covers it). modelDocument.ts shows it.

// What to show for an answer of `spellbook.model`: a document, or one sentence to say.
export type ModelView =
  | { title: string; text: string; problemLines: number[] }
  | { say: string };

// modelDocument turns the answer of `spellbook.model` into what to show:
// - `{ aggregate, lines, problems }` is the server's screen, then a blank line, `problems:` and
//   each problem indented by two spaces; `problemLines` are the lines of the problems, counted
//   from 0, so they can be coloured;
// - `{ not_aggregate, path }` and `{ stop }` are a sentence.
//
// Example: the 2 lines `Root Workout` and `  entries Vec<Entry>` with one problem give 6 lines,
// and `problemLines` is `[4]`.
export function modelDocument(reply: unknown): ModelView {
  const answer = (reply ?? {}) as { aggregate?: { name?: string }; lines?: string[]; problems?: string[]; not_aggregate?: string; path?: string; stop?: string };
  if (answer.stop !== undefined) return { say: answer.stop };
  if (answer.not_aggregate !== undefined) return { say: `${answer.path ?? 'the file'}: ${answer.not_aggregate}` };
  if (answer.lines === undefined) return { say: 'spellbook: the server answered something this version does not read' };
  const problems = answer.problems ?? [];
  const lines = problems.length === 0 ? answer.lines : [...answer.lines, '', 'problems:', ...problems.map(problem => `  ${problem}`)];
  const first = answer.lines.length + 2;
  return {
    title: `what spellbook read in ${answer.aggregate?.name ?? 'the file'}`,
    text: lines.join('\n'),
    problemLines: problems.map((_, index) => first + index),
  };
}
