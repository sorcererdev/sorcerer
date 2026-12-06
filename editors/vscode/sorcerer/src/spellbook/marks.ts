// Which stretches carry a hole's mark (no editor code, so node's test runner covers it);
// holeMarks.ts draws the hole look on them and ruleMarks.ts the rule look.

// A position in a document: a line from 0 and a UTF-16 column.
export interface MarkPosition {
  line: number;
  character: number;
}

// The part of a diagnostic this file reads.
export interface MarkDiagnostic {
  source?: string;
  code?: unknown;
  severity?: number;
  range: { start: MarkPosition; end: MarkPosition };
}

// holeRanges is the ranges of the diagnostics that are a hole's mark (source `spellbook`, code
// `hole`; a rule finding is not one, and neither is another tool's diagnostic), each once, in
// document order. A mark's range is its placeholder.
// Example: a hole mark on 9:4–9:14 and a commands-use-ports finding give [9:4–9:14].
export function holeRanges(diagnostics: readonly MarkDiagnostic[]): MarkDiagnostic['range'][] {
  const holes = diagnostics.filter(d => d.source === 'spellbook' && d.code === 'hole').map(d => d.range);
  const unique = [...new Map(holes.map(range => [key(range), range])).values()];
  return unique.sort((a, b) => a.start.line - b.start.line || a.start.character - b.start.character);
}

// How serious a rule finding is, as the icon on its line tells it.
export type RuleSeverity = 'error' | 'warning' | 'info';

// The rule look of one line.
export interface RuleLook {
  line: number;
  severity: RuleSeverity;
}

const BY_SEVERITY: RuleSeverity[] = ['error', 'warning', 'info'];

// ruleLooks is one look for each line with a rule finding (source `spellbook`, any code but
// `hole`), in line order. A line with several findings has its most severe one; a hint counts as
// info. `severity` is VS Code's: 0 error, 1 warning, 2 information, 3 hint.
//
// Example: a warning and an error on line 4 give `{ line: 4, severity: 'error' }`.
export function ruleLooks(diagnostics: readonly MarkDiagnostic[]): RuleLook[] {
  const worst = new Map<number, number>();
  for (const d of diagnostics.filter(d => d.source === 'spellbook' && d.code !== 'hole')) {
    const line = d.range.start.line;
    worst.set(line, Math.min(worst.get(line) ?? 3, d.severity ?? 0));
  }
  return [...worst].sort(([a], [b]) => a - b).map(([line, severity]) => ({ line, severity: BY_SEVERITY[Math.min(severity, 2)] }));
}

function key(range: MarkDiagnostic['range']): string {
  return `${range.start.line}:${range.start.character}-${range.end.line}:${range.end.character}`;
}
