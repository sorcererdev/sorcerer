// The test results document's pure part (no editor code, so node's test runner covers it): how
// the server's `sorcerer/testRun` notifications build the lines, and how the lines become text,
// colours, links and folds. testCommands.ts draws them.

// The roles a span can have, as the server names them (results_view.rs).
export const ROLES = ['passed', 'failed', 'broken', 'skipped', 'name', 'message', 'location', 'output', 'dim', 'key'] as const;
export type Role = (typeof ROLES)[number];

// A stretch of a line with a role. `start` and `end` are UTF-16 code units, which are the
// indices of a JavaScript string, so they need no conversion.
export interface Span {
  start: number;
  end: number;
  role: Role;
}

// Where a line goes to: a file and a line in it, counted from 0.
export interface Target {
  uri: string;
  line: number;
}

// One drawn line. `fold = 3` means the next 3 lines fold under this one.
export interface ResultLine {
  text: string;
  spans: Span[];
  target?: Target;
  fold?: number;
}

// What the document holds: the title of the run drawn last and its lines. `run` is that run's
// number (0 before any) and `source` the client that sent it. Run numbers start at 1 in every
// server, so `latest` keeps the highest run number seen per source: staleness is judged there.
export interface ResultsModel {
  run: number;
  source: string;
  latest: Readonly<Record<string, number>>;
  title: string;
  lines: ResultLine[];
}

export const EMPTY_RESULTS: ResultsModel = { run: 0, source: '', latest: {}, title: '', lines: [] };

// The notification's body: `started` or `ended` carry the title and every line (the document is
// replaced), `append` carries only the new lines.
export interface TestRunNotification {
  run: number;
  started?: string;
  ended?: string;
  append?: ResultLine[];
  lines?: ResultLine[];
}

// applyNotification is the model after one notification from `source` (one language client; a
// restarted client is a new source). A notification of an older run than the latest of that same
// source is ignored (it arrived late), and so is an `append` for a run that is not the one drawn.
// Another source's run numbers are never compared.
//
// Example: `started` of run 4 replaces run 3's lines; an `append` of run 3 that arrives after
// that changes nothing. A second source's run 1 is drawn even after the first reached run 5.
export function applyNotification(model: ResultsModel, note: TestRunNotification, source = ''): ResultsModel {
  if (note.run < (model.latest[source] ?? 0)) return model;
  const latest = { ...model.latest, [source]: note.run };
  if (note.started !== undefined) return { run: note.run, source, latest, title: note.started, lines: note.lines ?? [] };
  if (note.ended !== undefined) {
    const same = model.source === source && model.run === note.run;
    return { run: note.run, source, latest, title: note.ended, lines: note.lines ?? (same ? model.lines : []) };
  }
  if (note.append && note.run === model.run && source === model.source) return { ...model, lines: [...model.lines, ...note.append] };
  return model;
}

// fromResults is the model for the answer of `spellbook.testResults`, which has no run number:
// it never replaces a run that is already drawn.
export function fromResults(model: ResultsModel, answer: { title: string; lines: ResultLine[] }): ResultsModel {
  return model.run > 0 ? model : { ...model, title: answer.title, lines: answer.lines };
}

// A line of only `key` spans lists Neovim's keys (`⏎ go to   r run again …`); VS Code has its
// own, so the view leaves that last line out.
function isKeyHint(line: ResultLine): boolean {
  return line.spans.length > 0 && line.spans.every(span => span.role === 'key');
}

// shownLines are the lines to draw: all of them, without a last line that only lists keys.
export function shownLines(lines: readonly ResultLine[]): ResultLine[] {
  const last = lines[lines.length - 1];
  return last && isKeyHint(last) ? lines.slice(0, -1) : [...lines];
}

// documentText is the text of the results document: one line of text per line.
export function documentText(lines: readonly ResultLine[]): string {
  return shownLines(lines).map(line => line.text).join('\n');
}

// A stretch of the document: a line and the characters on it, both counted from 0.
export interface Stretch {
  line: number;
  start: number;
  end: number;
}

// rangesByRole are the stretches to colour, per role, in line order. A span that is empty or
// reaches past its line's end is cut to the line.
export function rangesByRole(lines: readonly ResultLine[]): Record<Role, Stretch[]> {
  const ranges = Object.fromEntries(ROLES.map(role => [role, [] as Stretch[]])) as Record<Role, Stretch[]>;
  shownLines(lines).forEach((line, index) => {
    for (const span of line.spans) {
      const end = Math.min(span.end, line.text.length);
      if (end > span.start && span.role in ranges) ranges[span.role].push({ line: index, start: span.start, end });
    }
  });
  return ranges;
}

// A link: the stretch to click and where it goes. `line` is counted from 1, as `#L12` is.
export interface LinkTarget extends Stretch {
  uri: string;
  targetLine: number;
}

// linksOf are the links of the lines that have a target. The link is the line's `location`
// span when it has one, else the whole text of the line.
//
// Example: a line `  tests/a.rs:12` with a location span over `tests/a.rs:12` and the target
// line 11 links that span to `…/tests/a.rs#L12`.
export function linksOf(lines: readonly ResultLine[]): LinkTarget[] {
  const found: LinkTarget[] = [];
  shownLines(lines).forEach((line, index) => {
    if (!line.target) return;
    const location = line.spans.find(span => span.role === 'location' && span.end > span.start);
    const start = location ? location.start : 0;
    const end = Math.min(location ? location.end : line.text.length, line.text.length);
    if (end > start) found.push({ line: index, start, end, uri: line.target.uri, targetLine: line.target.line + 1 });
  });
  return found;
}

// A fold: the lines from `start` to `end` (both counted from 0, `end` included) fold under `start`.
export interface Fold {
  start: number;
  end: number;
}

// foldsOf are the folds the lines ask for. A fold that reaches past the last line is cut to it,
// and one that would cover nothing is left out.
export function foldsOf(lines: readonly ResultLine[]): Fold[] {
  const shown = shownLines(lines);
  const folds: Fold[] = [];
  shown.forEach((line, index) => {
    const end = Math.min(index + (line.fold ?? 0), shown.length - 1);
    if (end > index) folds.push({ start: index, end });
  });
  return folds;
}

// Coalescer runs `render` at most once per `delayMs` however often `request` is called: the first
// request starts a timer and the render at its end covers every request made meanwhile. `flush`
// renders at once (when something is waiting) and cancels the timer. `setTimer` and `clearTimer`
// are the clock, so a test can drive it.
export class Coalescer<Timer = ReturnType<typeof setTimeout>> {
  private waiting: Timer | undefined;
  private pending = false;

  constructor(
    private readonly render: () => void,
    private readonly delayMs = 50,
    private readonly setTimer: (run: () => void, ms: number) => Timer = (run, ms) => setTimeout(run, ms) as unknown as Timer,
    private readonly clearTimer: (timer: Timer) => void = timer => clearTimeout(timer as unknown as ReturnType<typeof setTimeout>),
  ) {}

  request(): void {
    this.pending = true;
    if (this.waiting === undefined) this.waiting = this.setTimer(() => this.flush(), this.delayMs);
  }

  flush(): void {
    if (this.waiting !== undefined) this.clearTimer(this.waiting);
    this.waiting = undefined;
    if (!this.pending) return;
    this.pending = false;
    this.render();
  }
}
