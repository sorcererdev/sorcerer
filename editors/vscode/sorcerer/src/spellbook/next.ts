// What `spellbook.next` leaves to do after a step is started from code (no editor code, so
// node's test runner covers it); nextCommand.ts wires it to the editor.
import type { Enter, StatusReply } from './statusTree';

// A step started from code that the person has still to finish: the root, the sequence and the
// step's number, and the files (under the project's root, with `/`) that held the step's holes
// the last time the status was looked at. When its last hole is filled and the file saved, the
// step's check runs once.
export interface PendingCheck {
  root: string;
  sequence: string;
  step: number;
  files: string[];
}

// The arguments of the server's `spellbook.check`.
export interface CheckArgs {
  sequence: string;
  root: string;
  step: number;
}

// What a server's handshake says of `spellbook.next`: the server is still starting (the
// handshake has not ended, so nothing is known yet), it lists the command, or it is older than
// 0.17.
export type NextSupport = 'starting' | 'knows next' | 'older';

// nextSupportOf reads the handshake's result (the client's `initializeResult`, undefined until
// the handshake ends).
// Example: a result whose commands are `spellbook.status` and `spellbook.next` gives `knows next`.
export function nextSupportOf(handshake: { capabilities: { executeCommandProvider?: { commands?: string[] } } } | undefined): NextSupport {
  if (!handshake) return 'starting';
  return handshake.capabilities.executeCommandProvider?.commands?.includes('spellbook.next') ? 'knows next' : 'older';
}

// pendingOf is the step a form of `next` starts, to remember: the first step of the root's flows
// that is not done and whose `enter` is that very form. Two steps that share a generator are told
// apart by it. A status with no root, or no such step, gives undefined.
// Example: `next` opens generator `notes` for Workout, and step 1 of `notes` is not done and
// opens it, so it gives `{ root: 'Workout', sequence: 'notes', step: 1 }`.
export function pendingOf(status: StatusReply, form: Enter): PendingCheck | undefined {
  if (status.root === null) return undefined;
  const wanted = JSON.stringify(form);
  for (const flow of status.flows) {
    const step = flow.steps.find(each => each.status !== 'done' && JSON.stringify(each.enter) === wanted);
    if (step) return { root: status.root, sequence: flow.id, step: step.number, files: [] };
  }
  return undefined;
}

// afterApplyFromCode says what a save (or the apply itself) does with the remembered step, given
// the status asked just now:
// 1. `next` is that step's own check: run it, and forget the step (it runs once);
// 2. `next` is a hole of that step: keep waiting for the person to fill it;
// 3. anything else (`next` moved on, a hole of another step, nothing to do): forget it. A save of
//    an unrelated file never runs a check.
export function afterApplyFromCode(state: PendingCheck | undefined, status: StatusReply): { run?: CheckArgs; keep: PendingCheck | undefined } {
  const next = status.next?.do;
  if (!state || !next) return { keep: undefined };
  if ('check' in next && isStep(state, next.check)) return { run: { ...next.check }, keep: undefined };
  if ('hole' in next && holeOfStep(state, status, next.hole)) return { keep: { ...state, files: holeFilesOf(state, status) } };
  return { keep: undefined };
}

// saveSettlesStep says whether a save is worth asking the status for: the saved file is one of
// the files that held the step's holes, and none of those files still has unsaved changes. The
// server reads the status as edited, so a save of another file while the hole is filled but not
// saved would find the step ready and check the file on disk, which still has its placeholder.
// Example: holes in `notes/a.rs` and `notes/b.rs`; saving `a.rs` while `b.rs` is unsaved is not
// worth asking; saving `src/other.rs` never is.
export function saveSettlesStep(state: PendingCheck, saved: string, unsaved: readonly string[]): boolean {
  return state.files.includes(saved) && !unsaved.some(file => state.files.includes(file));
}

function holeFilesOf(state: PendingCheck, status: StatusReply): string[] {
  const step = status.flows.find(flow => flow.id === state.sequence)?.steps.find(each => each.number === state.step);
  return [...new Set(step?.holes.map(hole => hole.file) ?? [])];
}

function isStep(state: PendingCheck, check: CheckArgs): boolean {
  return check.root === state.root && check.sequence === state.sequence && check.step === state.step;
}

// whether the place is one of the remembered step's own holes (the status lists them under it)
function holeOfStep(state: PendingCheck, status: StatusReply, place: { path: string; line: number; column: number }): boolean {
  const step = status.flows.find(flow => flow.id === state.sequence)?.steps.find(each => each.number === state.step);
  return step?.holes.some(hole => hole.file === place.path && hole.line === place.line && hole.column === place.column) ?? false;
}
