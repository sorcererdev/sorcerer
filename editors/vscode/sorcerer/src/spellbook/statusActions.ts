import * as vscode from 'vscode';
import { endText } from './holes';
import { type ApplyReply, newFlow } from './newFlow';
import type { Shown, StatusPane } from './statusView';
import { checksTo, type Enter, rootChoices, type StatusNode, type StatusReply } from './statusTree';

// What each key of the status view does. Each takes the pane (what is shown and how to ask the
// server) and the row the key was pressed on.

const SAY_MS = 4000;

// enterRow does what the server says Enter does on a step (`form` runs the generator with the
// root given, `file` opens the file, `say` says the sentence for 4 seconds); on a hole it opens
// the file with the placeholder selected.
export async function enterRow(pane: StatusPane, node: StatusNode | undefined): Promise<void> {
  const shown = pane.shown();
  if (!node || !shown) return;
  if (node.open) return openAt(shown.folder, node.open);
  const enter = node.enter as Enter | undefined;
  if (enter && 'form' in enter) return generate(pane, shown, node, enter.form);
  if (enter && 'file' in enter) return openAt(shown.folder, { file: enter.file.path, line: enter.file.line, column: 1, endColumn: 1 });
  if (enter && 'say' in enter) vscode.window.setStatusBarMessage(enter.say, SAY_MS);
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

// switchRoot asks which root to show, among the roots with their progress.
export async function switchRoot(pane: StatusPane): Promise<void> {
  const shown = pane.shown();
  if (!shown || shown.reply.roots.length === 0) return;
  const picked = await vscode.window.showQuickPick(rootChoices(shown.reply), { title: 'spellbook status', placeHolder: 'Root' });
  if (picked) await pane.ask(shown.folder, [picked.root, null]);
}

// newRoot runs the generator that makes a new root, then shows the root of the first file it
// wrote.
export async function newRoot(pane: StatusPane): Promise<void> {
  const shown = pane.shown();
  const start = shown?.reply.start;
  const server = shown && pane.serverOf(shown.folder);
  if (!shown || !start || !server) return;
  const reply = await newFlow(server, pane.askerFor(shown.folder), { generator: start.generator, inputs: {}, openFirstHole: false });
  if (reply) await pane.ask(shown.folder, [null, reply.written[0] ?? null]);
}

// generate runs the step's generator with the root given. The apply leaves the first hole's file
// closed, so the focus stays in the view; then the status is asked again.
async function generate(pane: StatusPane, shown: Shown, node: StatusNode, form: { generator: string; given: Record<string, string> }): Promise<void> {
  const server = pane.serverOf(shown.folder);
  if (!server) return;
  const reply = await newFlow(server, pane.askerFor(shown.folder), { generator: form.generator, inputs: form.given, openFirstHole: false });
  if (!reply) return;
  vscode.window.setStatusBarMessage(endText(reply.written.length, placeholderHoles(reply), pane.shared.isRunning('conjure')), 10_000);
  const fresh = await pane.ask(shown.folder, [shown.reply.root, null]);
  if (fresh && node.step) await settle(pane, shown.folder, fresh, node.step, placeholderHoles(reply));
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
