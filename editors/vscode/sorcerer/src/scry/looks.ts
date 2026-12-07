// How scry's findings look in an editor (no editor code, so node's test runner covers it):
// which kind each finding is, and the words that go after its line. scryMarks.ts draws them.
// The cases of `firstSentence` (test/fixtures/first_sentence.json) include those the Neovim
// plugin's `signs.lua` is tested with (`tests/signs_spec.lua`; Neovim does not read this file yet).

// The kinds of finding scry gives, as the code of its diagnostic names them; any other code is `other`.
export type IssueType = 'bug' | 'assumption' | 'convention' | 'design' | 'other';

// What is drawn on one line: the finding's kind, whether the code changed since the review
// (`stale`), and the words after the line.
export interface LineLook {
  line: number;
  type: IssueType;
  stale: boolean;
  text: string;
}

// The part of a diagnostic this file reads; `line` counts from 0.
export interface LookDiagnostic {
  source?: string;
  code?: string;
  message: string;
  line: number;
}

const TYPES: readonly IssueType[] = ['bug', 'assumption', 'convention', 'design'];

// The mark in front of the words, the same as the Neovim plugin's signs.
const GLYPHS: Record<IssueType, string> = { bug: '!', assumption: '?', convention: '§', design: '~', other: '•' };

const STALE_SUFFIX = '-stale';

// firstSentence is the first line of the message up to the first `.`, `!` or `?` that is followed
// by a space, or the whole line when there is none; a sentence longer than `width` characters is
// cut to `width - 1` and ends with `…`.
//
// Example: `f adds two, not one. The caller expects one.` gives `f adds two, not one.`; with a
// width of 8, `abcdefghij.` gives `abcdefg…`.
export function firstSentence(message: string, width: number): string {
  const line = message.split('\n')[0].trim();
  const sentence = /^(.*?[.!?])\s/.exec(line)?.[1] ?? line;
  const characters = Array.from(sentence);
  return characters.length > width ? `${characters.slice(0, width - 1).join('')}…` : sentence;
}

// looksOf is one look for each line that has a scry finding, in line order. A line with several
// findings has the look of the first one given, as the Neovim plugin draws one sign a line.
// The code of a finding is its kind, with `-stale` after it when the code changed since:
// `bug`, `bug-stale`; a code that is none of the kinds is `other`.
//
// Example: a `convention` finding and a `bug` finding on line 3 give one look, the convention's.
export function looksOf(diagnostics: readonly LookDiagnostic[], width: number): LineLook[] {
  const first = new Map<number, LineLook>();
  for (const d of diagnostics.filter(d => d.source === 'scry')) {
    if (!first.has(d.line)) first.set(d.line, lookOf(d, width));
  }
  return [...first.values()].sort((a, b) => a.line - b.line);
}

function lookOf(d: LookDiagnostic, width: number): LineLook {
  const code = d.code ?? '';
  const stale = code.endsWith(STALE_SUFFIX);
  const kind = stale ? code.slice(0, -STALE_SUFFIX.length) : code;
  const type = TYPES.find(known => known === kind) ?? 'other';
  return { line: d.line, type, stale, text: `${GLYPHS[type]} ${firstSentence(d.message, width)}` };
}
