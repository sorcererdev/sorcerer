// The status of a root as a tree of rows (no editor code, so node's test runner covers it). The
// server words everything: a step's line, its notes, a hole's text and the sentence of a problem
// come from `spellbook.status` and are shown as they are. This file only decides the shape: which
// row sits under which, which icon a row has and which rows are dimmed.

// What `spellbook.status` answers (`RootStatus` in crates/spellbook/src/domain/step_status.rs).
export interface StatusReply {
  root: string | null;
  feature: string | null;
  label: string;
  headline: string;
  done: boolean;
  trusted: boolean;
  problem: string | null;
  flows: FlowShown[];
  roots: RootSummary[];
  start?: { generator: string; label: string };
  next?: { text: string; do: Enter } | null;
}

export interface FlowShown {
  id: string;
  name: string;
  input: string;
  steps: StepShown[];
}

export interface StepShown {
  number: number;
  name: string;
  key: string;
  generator: string | null;
  status: string;
  mark: string;
  line: string;
  notes: string[];
  holes: HoleShown[];
  check: { state: string; at?: string; command: string } | null;
  enter: Enter;
}

// A hole's place: its file under the project's root (with `/`), the line and the columns from 1.
export interface HoleShown {
  name: string;
  kind: string;
  file: string;
  line: number;
  column: number;
  end_column: number;
  text: string;
}

export interface RootSummary {
  name: string;
  feature: string;
  label: string;
  mark: string;
  progress: string;
  shown: boolean;
}

// What Enter does, as the server says it. `hole`, `check` and `status` only come in `next.do`.
export type Enter =
  | { form: { generator: string; given: Record<string, string> } }
  | { file: { path: string; line: number } }
  | { say: string }
  | { hole: { path: string; line: number; column: number } }
  | { check: { sequence: string; root: string; step: number } }
  | { status: { root: string } };

export type StatusIcon = 'done' | 'half' | 'todo' | 'hole' | 'note' | 'output' | 'checkFailed' | 'problem' | 'checking';

// One row of the tree. `step` is set on a step's row only; `open` on a hole's row (the place of
// its placeholder, columns from 1); `enter` is the server's own `enter`, passed back as it came.
export interface StatusNode {
  id: string;
  label: string;
  description?: string;
  icon: StatusIcon;
  dimmed: boolean;
  folded: 'none' | 'collapsed' | 'expanded';
  step?: { sequence: string; number: number };
  open?: { file: string; line: number; column: number; endColumn: number };
  enter?: unknown;
  children: StatusNode[];
}

// stepKey names a step in the sets and maps the tree is drawn with.
// Example: `Workout/aggregate/3`.
export function stepKey(root: string | null, sequence: string, number: number): string {
  return `${root ?? ''}/${sequence}/${number}`;
}

// statusTree is the rows to draw for a reply: the problem first (or, for a project with no root,
// the sentence that says why), then the steps; with more than one sequence each has a row of its
// own with its steps under it. `checking` holds the `stepKey`s of the checks running, `outputs`
// the last lines of each failed check by `stepKey`.
export function statusTree(reply: StatusReply, checking: ReadonlySet<string>, outputs: ReadonlyMap<string, string[]>): StatusNode[] {
  const step = (flow: FlowShown) => (shown: StepShown) => stepRow(reply.root, flow, shown, checking, outputs);
  const flows = reply.flows.length > 1
    ? reply.flows.map(flow => flowRow(reply.root, flow, flow.steps.map(step(flow))))
    : reply.flows.flatMap(flow => flow.steps.map(step(flow)));
  return [...sentenceRow(reply), ...flows];
}

// statusHeading is what the view says above its rows: the root's label and the headline.
// Example: `{ title: 'workouts · Workout', description: '2 of 4 steps done' }`. A project with
// no root has no label (an empty title).
export function statusHeading(reply: StatusReply): { title: string; description: string } {
  return { title: reply.label, description: reply.headline };
}

// rootChoices is the roots to switch to, each as a pick: the mark and label, its progress, and
// the name to ask the server for (`feature::Name` when two features have a root of that name).
export function rootChoices(reply: StatusReply): { label: string; description: string; root: string }[] {
  return reply.roots.map(root => ({ label: `${root.mark} ${root.label}`, description: root.progress, root: rootKey(reply.roots, root) }));
}

// checksTo is the numbers of the steps to check so that step `target` of the flow gets checked:
// each earlier step whose check is stale, then the target.
// Example: steps 1 (passed), 2 (files changed) and 3 (the target) give `[2, 3]`.
export function checksTo(flow: FlowShown, target: number): number[] {
  const stale = flow.steps.filter(step => step.number < target && isStale(step)).map(step => step.number);
  return [...stale, target];
}

// A step's check is worth running before a later step's when it was not run or its files
// changed, the step does not wait and no hole holds it back (a check would fail on the
// placeholders).
function isStale(step: StepShown): boolean {
  const state = step.check?.state;
  return (state === 'not run' || state === 'files changed') && step.status !== 'waits' && step.holes.length === 0;
}

function rootKey(roots: RootSummary[], root: RootSummary): string {
  const shared = roots.some(other => other !== root && other.name === root.name);
  return shared ? `${root.feature}::${root.name}` : root.name;
}

// The row for a sentence about the root as a whole: the problem, and when the project has no
// root at all the headline that says why.
function sentenceRow(reply: StatusReply): StatusNode[] {
  const sentence = reply.problem ?? (reply.root === null ? reply.headline : undefined);
  return sentence ? [row({ id: 'problem', label: sentence, icon: 'problem' })] : [];
}

function flowRow(root: string | null, flow: FlowShown, steps: StatusNode[]): StatusNode {
  const done = flow.steps.filter(step => step.status === 'done').length;
  const icon = done === flow.steps.length ? 'done' : done > 0 || flow.steps.some(step => step.status === 'partial') ? 'half' : 'todo';
  return row({ id: `flow:${root ?? ''}:${flow.id}`, label: flow.name, icon, folded: 'expanded', children: steps });
}

function stepRow(root: string | null, flow: FlowShown, step: StepShown, checking: ReadonlySet<string>, outputs: ReadonlyMap<string, string[]>): StatusNode {
  const key = stepKey(root, flow.id, step.number);
  const id = `step:${key}:${step.name}`;
  const children = [
    ...step.notes.map((note, at) => row({ id: `${id}/note/${at}`, label: note, icon: 'note', dimmed: true })),
    ...step.holes.map(hole => holeRow(id, hole)),
    ...failedCheckRow(id, outputs.get(key)),
  ];
  return row({
    id,
    label: `${step.number} ${step.name}`,
    description: step.line,
    icon: checking.has(key) ? 'checking' : iconOfMark(step.mark),
    folded: children.length > 0 ? 'expanded' : 'none',
    step: { sequence: flow.id, number: step.number },
    enter: step.enter,
    children,
  });
}

function holeRow(stepId: string, hole: HoleShown): StatusNode {
  const open = { file: hole.file, line: hole.line, column: hole.column, endColumn: hole.end_column };
  return row({ id: `${stepId}/hole/${hole.name}/${hole.file}:${hole.line}`, label: hole.text, icon: 'hole', open });
}

// The failed check's output, one row per line, folded away until opened; nothing without output.
function failedCheckRow(stepId: string, output: string[] | undefined): StatusNode[] {
  if (!output || output.length === 0) return [];
  const lines = output.map((line, at) => row({ id: `${stepId}/output/${at}`, label: line, icon: 'output', dimmed: true }));
  return [row({ id: `${stepId}/output`, label: 'check failed', icon: 'checkFailed', folded: 'collapsed', children: lines })];
}

// The server's mark for a step: ✔ done, ◐ started, ○ not started or waiting.
function iconOfMark(mark: string): StatusIcon {
  if (mark === '✔') return 'done';
  return mark === '◐' ? 'half' : 'todo';
}

// A row with the plain defaults: not dimmed, not folded, no children.
function row(given: Pick<StatusNode, 'id' | 'label' | 'icon'> & Partial<StatusNode>): StatusNode {
  return { dimmed: false, folded: 'none', children: [], ...given };
}
