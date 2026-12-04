// What the status bar draws of lackey's task, from the `sorcerer/task` notification: the
// server sends the task's whole state (its steps, files, journal: the internals book, "The
// server", has the message); the status bar needs its sentence, its clock and its line.
export interface TaskStatus {
  task: string;
  title: string;
  // working | waitingForAnswer | waitingForPermission | quiet | ended
  standing: string;
  // what it does now, without its title or clock: `5 of 16 · writing invoice.py · $0.61`
  text: string;
  // when this run started, in milliseconds since the epoch, and the earlier runs' seconds
  startedAt: number;
  earlierSeconds: number;
  // the instruction's line (from 0), where a click on the status bar goes
  home: { uri: string; line: number };
}

// parseTask reads a `sorcerer/task` message; anything without a task, a sentence, a start
// and a home is no task (nothing is drawn).
export function parseTask(params: unknown): TaskStatus | undefined {
  const view = params as Partial<Record<keyof TaskStatus, unknown>> | null | undefined;
  if (typeof view?.task !== 'string' || typeof view.title !== 'string' || typeof view.text !== 'string'
    || typeof view.standing !== 'string' || typeof view.startedAt !== 'string') return undefined;
  const startedAt = Date.parse(view.startedAt);
  const home = view.home as { uri?: unknown; line?: unknown } | null | undefined;
  if (Number.isNaN(startedAt) || typeof home?.uri !== 'string' || typeof home.line !== 'number') return undefined;
  const earlierSeconds = typeof view.earlierSeconds === 'number' ? view.earlierSeconds : 0;
  return { task: view.task, title: view.title, standing: view.standing, text: view.text, startedAt, earlierSeconds,
    home: { uri: home.uri, line: home.line } };
}

// taskStatusText is the status bar's text for a task at the time `now` (milliseconds): the
// sentence the server wrote, then the clock, ticked here from the task's start so it moves
// between two messages; undefined once the task has ended.
//
// Example: 252 seconds after the start, `$(sync~spin) lackey: rename Order · 5 of 16 · writing
// invoice.py · $0.61 · 4m12s`.
export function taskStatusText(task: TaskStatus, now: number): string | undefined {
  if (task.standing === 'ended') return undefined;
  const seconds = task.earlierSeconds + Math.max(0, Math.floor((now - task.startedAt) / 1000));
  return `$(sync~spin) lackey: ${task.title} · ${task.text} · ${clockText(seconds)}`;
}

// clockText is a time as lackey writes it: `9s`, `4m12s`.
function clockText(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  return minutes === 0 ? `${seconds}s` : `${minutes}m${String(seconds % 60).padStart(2, '0')}s`;
}
