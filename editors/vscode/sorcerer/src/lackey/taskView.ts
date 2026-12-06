// The task view's pure part (no editor code, so node's test runner covers it): the server's
// `sorcerer/task` message read whole, and the tree the explorer draws from it. The server
// writes the title, the steps, the files and the journal; this file adds the headings, the
// clock and the words of a state. taskTreeView.ts puts the tree on screen.
import { clockText, parseTask, type TaskStatus } from './taskStatus';

export interface StepView {
  text: string;
  // done | doing | waiting
  state: string;
}

export interface FileView {
  uri: string;
  relative: string;
  // its first changed line, from 0
  line: number;
  added: number;
  taken: number;
  // saved | unsaved | closedUnsaved
  saved: string;
  new: boolean;
}

export interface QuestionView {
  text: string;
  uri: string;
  line: number;
  inNote: boolean;
}

export interface JournalEntry {
  seconds: number;
  // said | step done | tool | …
  kind: string;
  text: string;
}

// A task as the view draws it: what the status bar reads of it, and everything else it sends.
export interface TaskView extends TaskStatus {
  spentUsd: number;
  capUsd: number;
  // `unknownCountedHigh` while a model the task used has no known price, so its calls are
  // counted at the dearest known one; `known` otherwise.
  pricing: 'known' | 'unknownCountedHigh';
  steps: StepView[];
  question: QuestionView | undefined;
  files: FileView[];
  journal: JournalEntry[];
}

// parseTaskView reads a `sorcerer/task` message whole; anything that is no task for the status
// bar is none, and a list the server left out is empty.
export function parseTaskView(params: unknown): TaskView | undefined {
  const status = parseTask(params);
  if (!status) return undefined;
  const message = params as Record<string, unknown>;
  return {
    ...status,
    spentUsd: numberOr0(message.spentUsd),
    capUsd: numberOr0(message.capUsd),
    pricing: message.pricing === 'unknownCountedHigh' ? 'unknownCountedHigh' : 'known',
    steps: listOf(message.steps, step => typeof step.text === 'string' && typeof step.state === 'string'
      ? { text: step.text, state: step.state } : undefined),
    question: questionOf(message.question),
    files: listOf(message.files, fileOf),
    journal: listOf(message.journal, entry => typeof entry.text === 'string'
      ? { seconds: numberOr0(entry.seconds), kind: typeof entry.kind === 'string' ? entry.kind : '', text: entry.text } : undefined),
  };
}

type Loose = Record<string, unknown>;

function listOf<T>(list: unknown, read: (item: Loose) => T | undefined): T[] {
  if (!Array.isArray(list)) return [];
  return list.flatMap(item => (item && typeof item === 'object' ? read(item as Loose) ?? [] : []));
}

function numberOr0(value: unknown): number {
  return typeof value === 'number' ? value : 0;
}

function fileOf(file: Loose): FileView | undefined {
  if (typeof file.uri !== 'string' || typeof file.relative !== 'string') return undefined;
  return {
    uri: file.uri, relative: file.relative, line: numberOr0(file.line), added: numberOr0(file.added),
    taken: numberOr0(file.taken), saved: typeof file.saved === 'string' ? file.saved : 'saved', new: file.new === true,
  };
}

function questionOf(question: unknown): QuestionView | undefined {
  const asked = question as Loose | null | undefined;
  if (typeof asked?.text !== 'string' || typeof asked.uri !== 'string') return undefined;
  return { text: asked.text, uri: asked.uri, line: numberOr0(asked.line), inNote: asked.inNote === true };
}

// One row of the tree, with nothing of the editor in it: `icon` is a codicon's name, `open` how
// the row starts (the person's own folding is kept by the editor, by `id`), `context` what a
// menu may ask of a file's row, `file` and `at` where a click or a key goes (lines from 0).
export interface TaskNode {
  id: string;
  kind: 'header' | 'steps' | 'question' | 'files' | 'journal' | 'step' | 'ask' | 'file' | 'entry';
  label: string;
  description?: string;
  tooltip?: string;
  icon?: string;
  open: 'expanded' | 'collapsed' | 'none';
  context?: 'saved' | 'unsaved' | 'lost';
  file?: { uri: string; line: number };
  at?: { uri: string; line: number };
  children: TaskNode[];
}

// taskTree is the five rows of a task at the time `now` (milliseconds): the header (title,
// state, clock, spend), then Steps, Question, Files and Journal, each with everything the server
// sent and nothing cut off; the view folds. The ids do not change from one redraw to the next,
// so the editor keeps what the person folded.
export function taskTree(task: TaskView, now: number): TaskNode[] {
  return [headerNode(task, now), stepsNode(task), questionNode(task), filesNode(task), journalNode(task)];
}

function node(fields: Omit<TaskNode, 'children' | 'open'> & Partial<Pick<TaskNode, 'children' | 'open'>>): TaskNode {
  const children = fields.children ?? [];
  return { open: children.length > 0 ? 'expanded' : 'none', ...fields, children };
}

// The header's description, at `now`: `running · 4m12s · $0.61 of $2.00`.
function headerNode(task: TaskView, now: number): TaskNode {
  const description = [stateText(task), clockOf(task, now), spendText(task)].join(' · ');
  return node({ id: 'header', kind: 'header', label: task.title, description, tooltip: task.text, at: task.home });
}

// The spend against the cap, and how it was counted: `$0.61 of $2.00`, or
// `$0.61 of $2.00 (price unknown, counted high)` when a model the task used has no known price.
function spendText(task: TaskView): string {
  const spend = `$${task.spentUsd.toFixed(2)} of $${task.capUsd.toFixed(2)}`;
  return task.pricing === 'unknownCountedHigh' ? `${spend} (price unknown, counted high)` : spend;
}

// The state's words: `running`, `done`, `kept`, … and, when the task waits on the person, what for.
function stateText(task: TaskView): string {
  if (task.standing === 'waitingForAnswer') return 'waiting for your answer';
  if (task.standing === 'waitingForPermission') return 'waiting for you';
  return task.state;
}

// The clock ticks only while the agent runs; otherwise it is the seconds of every run.
function clockOf(task: TaskView, now: number): string {
  const runs = task.state === 'running' || task.state === 'asking';
  return clockText(task.earlierSeconds + (runs ? Math.max(0, Math.floor((now - task.startedAt) / 1000)) : 0));
}

const STEP_ICONS: Record<string, string> = { done: 'check', doing: 'sync~spin', waiting: 'circle-outline' };

function stepsNode(task: TaskView): TaskNode {
  const done = task.steps.filter(step => step.state === 'done').length;
  const description = task.steps.length === 0 ? `no list kept · ${task.files.length} files` : `${done} of ${task.steps.length}`;
  const children = task.steps.map((step, index) => node({
    id: `step:${index}`, kind: 'step', label: step.text, icon: STEP_ICONS[step.state] ?? 'circle-outline',
  }));
  return node({ id: 'steps', kind: 'steps', label: 'Steps', description, children });
}

// The open question: its first line, and where it is. A click runs the server's `lackey.goToQuestion`,
// which puts the cursor on the answer line under the question.
function questionNode(task: TaskView): TaskNode {
  const question = task.question;
  if (!question) return node({ id: 'question', kind: 'question', label: 'Question', description: '(none)' });
  const place = question.inNote ? "in the task's note" : `in ${relativeOf(task, question.uri)}:${question.line + 1}`;
  const ask = node({
    id: 'ask', kind: 'ask', label: question.text.split('\n')[0], description: place, tooltip: question.text, icon: 'question',
    at: { uri: question.uri, line: question.line },
  });
  return node({ id: 'question', kind: 'question', label: 'Question', children: [ask] });
}

// A path relative to the project's root, as far as the server named it.
function relativeOf(task: TaskView, uri: string): string {
  const named = task.files.find(file => file.uri === uri)?.relative;
  return named ?? decodeURIComponent(uri.replace(/^file:\/\//, '')).replace(/^\/([a-zA-Z]:)/, '$1');
}

function filesNode(task: TaskView): TaskNode {
  const notSaved = task.files.filter(file => file.saved === 'unsaved').length;
  const description = `${task.files.length} touched · ${notSaved} not saved`;
  return node({ id: 'files', kind: 'files', label: 'Files', description, children: task.files.map(fileNode) });
}

// `+12 −12 · not saved`; a file closed without saving has lost the task's write.
function fileNode(file: FileView): TaskNode {
  const parts = [`+${file.added} −${file.taken}`];
  if (file.saved === 'unsaved') parts.push('not saved');
  if (file.new) parts.push('new');
  if (file.saved === 'closedUnsaved') parts.push("closed unsaved: the task's change is lost, there is nothing to save");
  const context = file.saved === 'unsaved' ? 'unsaved' : file.saved === 'closedUnsaved' ? 'lost' : 'saved';
  const icon = { unsaved: 'circle-filled', lost: 'error', saved: 'file' }[context];
  return node({
    id: `file:${file.uri}`, kind: 'file', label: file.relative, description: parts.join(' · '), icon, context,
    file: { uri: file.uri, line: file.line },
  });
}

// The whole journal, oldest first, each entry on one line (its full text is the tooltip). It
// starts folded; the view scrolls.
function journalNode(task: TaskView): TaskNode {
  if (task.journal.length === 0) return node({ id: 'journal', kind: 'journal', label: 'Journal', description: '(nothing yet)' });
  const children = task.journal.map((entry, index) => node({
    id: `entry:${index}`, kind: 'entry', label: entryText(entry), tooltip: entry.text,
  }));
  return node({ id: 'journal', kind: 'journal', label: 'Journal', description: `${children.length}`, open: 'collapsed', children });
}

// `4m02s  said: Now the billing package.`; a tool's text stands alone.
function entryText(entry: JournalEntry): string {
  const text = entry.text.replace(/\s*\n\s*/g, ' ');
  return `${clockText(entry.seconds)}  ${entry.kind === 'tool' || entry.kind === '' ? text : `${entry.kind}: ${text}`}`;
}
