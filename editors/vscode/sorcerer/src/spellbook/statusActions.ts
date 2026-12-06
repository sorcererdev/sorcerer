import * as vscode from 'vscode';
import { endText } from './holes';
import { finish } from './newCommand';
import type { ApplyReply } from './newFlow';
import type { Shown, StatusPane } from './statusView';
import { checksTo, type Enter, rootChoices, type StatusNode, type StatusReply } from './statusTree';

// What each key of the status view does. Each takes the pane (what is shown and how to ask the
// server) and the row the key was pressed on.

const SAY_MS = 4000;
// the command VS Code makes for each view, which shows the view and focuses it
const FOCUS_THE_VIEW = 'sorcerer.spellbookStatus.focus';

type FormEnter = { generator: string; given: Record<string, string> };

// enterRow does what the server says Enter does on a step's row (see runEnter); on a hole it
// opens the file with the placeholder selected.
export async function enterRow(pane: StatusPane, node: StatusNode | undefined): Promise<void> {
  const shown = pane.shown();
  if (!node || !shown) return;
  if (node.open) return openAt(shown.folder, node.open);
  const enter = node.enter as Enter | undefined;
  if (enter) await runEnter(pane, shown, enter, { by: 'view', node });
}

// Where an Enter comes from: a row of the status view, or code (the lens, the lightbulb, the
// key), which opens the first hole of a generator's files and has its own hole session.
export type EnterFrom = { by: 'view'; node: StatusNode } | { by: 'code' };

// runEnter does what the server says to do, from the view's row or from code:
// - `form` runs the generator with the root given (what apply did is the answer);
// - `file` opens the file, `hole` the file with the placeholder selected;
// - `check` runs the step's check, `status` shows the root in the status view;
// - `say` says the sentence for 4 seconds.
export async function runEnter(pane: StatusPane, shown: Shown, enter: Enter, from: EnterFrom): Promise<ApplyReply | undefined> {
  if ('form' in enter) return from.by === 'view' ? generate(pane, shown, from.node, enter.form) : generateFromCode(pane, shown, enter.form);
  if ('file' in enter) await openAt(shown.folder, { file: enter.file.path, line: enter.file.line, column: 1, endColumn: 1 });
  else if ('hole' in enter) await openAt(shown.folder, holePlace(shown.reply, enter.hole));
  else if ('check' in enter) await pane.runChecks(shown.folder, enter.check.sequence, [enter.check.step], enter.check.root);
  else if ('status' in enter) await pane.showRoot(shown.folder, enter.status.root);
  else vscode.window.setStatusBarMessage(enter.say, SAY_MS);
  return undefined;
}

// runCheckOf runs the check of the step the row belongs to, after the stale checks before it
// (see checksTo); a done step says so instead.
export async function runCheckOf(pane: StatusPane, node: StatusNode | undefined): Promise<void> {
  const shown = pane.shown();
  const row = shown && node && stepRowOf(pane, node);
  if (!shown || !row?.step) return;
  const { sequence, number } = row.step;
  const flow = shown.reply.flows.find(each => each.id === sequence);
  const line = flow?.steps.find(each => each.number === number);
  if (!flow || !line) return;
  if (line.status === 'done') return void vscode.window.setStatusBarMessage(sayOf(row) ?? '', SAY_MS);
  await pane.runChecks(shown.folder, flow.id, checksTo(flow, line.number));
}

// holePlace is the place of the hole `next` points at, with the columns of its placeholder (the
// status lists the hole under its step); the whole placeholder is selected when it is listed, else
// only the cursor is put there.
function holePlace(reply: StatusReply, hole: { path: string; line: number; column: number }): { file: string; line: number; column: number; endColumn: number } {
  const listed = reply.flows.flatMap(flow => flow.steps).flatMap(step => step.holes)
    .find(each => each.file === hole.path && each.line === hole.line && each.column === hole.column);
  return { file: hole.path, line: hole.line, column: hole.column, endColumn: listed?.end_column ?? hole.column };
}

// switchRoot asks which root to show, among the roots with their progress.
export async function switchRoot(pane: StatusPane): Promise<void> {
  const shown = pane.shown();
  if (!shown || shown.reply.roots.length === 0) return;
  const picked = await vscode.window.showQuickPick(rootChoices(shown.reply), { title: 'spellbook status', placeHolder: 'Root' });
  if (picked) await pane.ask(shown.folder, [picked.root, null]);
}

// newRoot runs the generator that makes a new root, gives the focus back to the view (see
// generate), then shows the root of the first file it wrote.
export async function newRoot(pane: StatusPane): Promise<void> {
  const shown = pane.shown();
  const start = shown?.reply.start;
  if (!shown || !start || !pane.serverOf(shown.folder)) return;
  const reply = await pane.generate(shown.folder, { generator: start.generator, inputs: {}, openFirstHole: false });
  await vscode.commands.executeCommand(FOCUS_THE_VIEW);
  if (reply) await pane.ask(shown.folder, [null, reply.written[0] ?? null]);
}

// generate runs the step's generator with the root given, in the generator window when it can.
// The apply leaves the first hole's file closed; the window took the focus, and closing it gives
// the focus to the editor behind, so the focus is given back to the view, applied or not, where
// `r`, `s` and `n` work. Then the status is asked again.
async function generate(pane: StatusPane, shown: Shown, node: StatusNode, form: FormEnter): Promise<ApplyReply | undefined> {
  if (!pane.serverOf(shown.folder)) return undefined;
  const reply = await pane.generate(shown.folder, { generator: form.generator, inputs: form.given, openFirstHole: false });
  await vscode.commands.executeCommand(FOCUS_THE_VIEW);
  if (!reply) return undefined;
  vscode.window.setStatusBarMessage(endText(reply.written.length, placeholderHoles(reply), pane.shared.isRunning('conjure')), 10_000);
  const fresh = await pane.ask(shown.folder, [shown.reply.root, null]);
  if (fresh && node.step) await settle(pane, shown.folder, fresh, node.step, placeholderHoles(reply));
  return reply;
}

// generateFromCode runs the generator with the root given, in the generator window when it can,
// as Spellbook: New does: the first hole
// is shown, and its file becomes a hole session. The status view asks again once files are
// written.
async function generateFromCode(pane: StatusPane, shown: Shown, form: FormEnter): Promise<ApplyReply | undefined> {
  if (!pane.serverOf(shown.folder)) return undefined;
  const reply = await pane.generate(shown.folder, { generator: form.generator, inputs: form.given });
  if (!reply) return undefined;
  pane.askSoon();
  await finish(shown.folder, reply, pane.askerFor(shown.folder), (written, holes) => endText(written, holes, pane.shared.isRunning('conjure')), pane.shared);
  return reply;
}

function placeholderHoles(reply: ApplyReply): number {
  return reply.holes.filter(hole => hole.source === 'placeholder').length;
}

// settle puts the selection on the step the apply made, or on its first hole when it left any;
// a step that left nothing to fill in is checked at once in a trusted project, when it has a
// check.
async function settle(pane: StatusPane, folder: vscode.WorkspaceFolder, fresh: StatusReply, step: { sequence: string; number: number }, holesLeft: number): Promise<void> {
  const row = pane.allRows().find(each => each.step?.sequence === step.sequence && each.step.number === step.number);
  const target = holesLeft > 0 ? row?.children.find(child => child.open) ?? row : row;
  if (target) await pane.reveal(target);
  const hasCheck = fresh.flows.find(flow => flow.id === step.sequence)?.steps.find(each => each.number === step.number)?.check;
  if (fresh.trusted && holesLeft === 0 && hasCheck) await pane.runChecks(folder, step.sequence, [step.number]);
}

// stepRowOf is the step's row a row belongs to: the row itself, or the one whose notes, holes or
// output it is.
function stepRowOf(pane: StatusPane, node: StatusNode): StatusNode | undefined {
  if (node.step) return node;
  return pane.allRows().find(row => row.step && contains(row, node));
}

function contains(row: StatusNode, node: StatusNode): boolean {
  return row.children.some(child => child.id === node.id || contains(child, node));
}

// the sentence a done step says (the server's)
function sayOf(step: StatusNode): string | undefined {
  const enter = step.enter as Enter | undefined;
  return enter && 'say' in enter ? enter.say : undefined;
}

// openAt opens a file of the folder (a path from its root with `/`) with the place selected: the
// line and the columns count from 1.
async function openAt(folder: vscode.WorkspaceFolder, place: { file: string; line: number; column: number; endColumn: number }): Promise<void> {
  const uri = vscode.Uri.joinPath(folder.uri, ...place.file.split('/'));
  const start = new vscode.Position(Math.max(place.line - 1, 0), Math.max(place.column - 1, 0));
  const end = new vscode.Position(start.line, Math.max(place.endColumn - 1, start.character));
  try {
    await vscode.window.showTextDocument(uri, { selection: new vscode.Range(start, end) });
  } catch (err) {
    void vscode.window.showWarningMessage(`spellbook: could not open ${place.file}: ${err instanceof Error ? err.message : String(err)}`);
  }
}
