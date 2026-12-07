import { relative, sep } from 'node:path';
import * as vscode from 'vscode';
import type { LanguageClient } from 'vscode-languageclient/node';
import { folderHere } from './asker';
import { afterApplyFromCode, nextSupportOf, type PendingCheck, pendingOf, saveSettlesStep } from './next';
import type { Server } from './newFlow';
import { runEnter } from './statusActions';
import { fileInHand, type Shown, type StatusPane } from './statusView';
import type { Enter, StatusReply } from './statusTree';

// registerNext makes `spellbook.next [root?, what?]` and `spellbook.open [generator, given]`: what the server's code lens (the root's own
// line), the first lightbulb action and `ctrl+m b n` run. The command asks the status again and does
// what its `next` says, so a click after edits never runs a stale action; `what` `status` shows the
// root in the status view instead. With no root (the key), the root of the file in hand.
// `spellbook.open` is what the lightbulb's generator actions run (the next step among them): it
// runs that generator with those inputs given. A step started from either that leaves holes is
// remembered, and the save that finishes it runs its check once.
export function registerNext(context: vscode.ExtensionContext, clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined, pane: StatusPane): void {
  const remembered = new RememberedChecks(pane);
  context.subscriptions.push(
    vscode.commands.registerCommand('spellbook.next', (root?: string, what?: string) => nextHere(clientFor, pane, remembered, root, what)),
    vscode.commands.registerCommand('spellbook.open', (generator: string, given?: Record<string, string>) => openHere(clientFor, pane, remembered, generator, given ?? {})),
    vscode.workspace.onDidSaveTextDocument(doc => void remembered.saved(doc)),
  );
}

// nextHere runs `spellbook.next` in the folder here:
// 1. a server still starting says so; one that does not list `spellbook.next` (before 0.17)
//    is told it needs 0.17;
// 2. the status of the root given, else of the file in hand, is asked (a stop is said);
// 3. `what` `status` shows it; no next step says where the root stands; else the step's `do` runs;
// 4. a form that began a step is remembered for the check.
async function nextHere(clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined, pane: StatusPane, remembered: RememberedChecks, root?: string, what?: string): Promise<void> {
  const folder = await folderHere();
  if (!folder) return;
  const client = clientFor(folder);
  if (!client) return void vscode.window.showWarningMessage(notRunningText(folder));
  const support = nextSupportOf(client.initializeResult);
  if (support === 'starting') return void vscode.window.showWarningMessage(stillStartingText(folder));
  if (support === 'older') return void vscode.window.showWarningMessage(needsNewerText());
  const server = pane.serverOf(folder);
  const status = server && await askedStatus(server, root ? [root, null] : [null, fileInHand(folder)], text => void vscode.window.showWarningMessage(text));
  if (!status) return;
  if (what === 'status' && status.root) return pane.showRoot(folder, status.root);
  if (!status.next) return void vscode.window.setStatusBarMessage(status.headline, 10_000);
  await doneFromCode(pane, remembered, { folder, reply: status }, status.next.do);
}

// openHere runs a generator the lightbulb offered, with the inputs given (the root, for a step):
// as `next` does when `next` is that form.
async function openHere(clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined, pane: StatusPane, remembered: RememberedChecks, generator: string, given: Record<string, string>): Promise<void> {
  const folder = await folderHere();
  const server = folder && clientFor(folder) && pane.serverOf(folder);
  if (!folder || !server) return;
  const status = await askedStatus(server, [given.root ?? null, given.root ? null : fileInHand(folder)], text => void vscode.window.showWarningMessage(text));
  if (status) await doneFromCode(pane, remembered, { folder, reply: status }, { form: { generator, given } });
}

// doneFromCode does what `enter` says and, for a form that began a step, remembers the step.
async function doneFromCode(pane: StatusPane, remembered: RememberedChecks, shown: Shown, enter: Enter): Promise<void> {
  const reply = await runEnter(pane, shown, enter, { by: 'code' });
  const pending = reply && pendingOf(shown.reply, enter);
  if (pending) await remembered.began(shown.folder, pending);
}

// askedStatus is the reply of `spellbook.status`; undefined for a stop (said with `say`) or a
// failure.
async function askedStatus(server: Server, request: [string | null, string | null], say: (text: string) => void): Promise<StatusReply | undefined> {
  try {
    const answer = await server.run('spellbook.status', request) as StatusReply | { stop: string };
    if ('stop' in answer) return void say(answer.stop);
    return answer;
  } catch (err) {
    return void say(failedText(err));
  }
}

// The steps started from code and not yet checked, one per folder and root: a second one in
// another root keeps the first. A step is forgotten when the server of its folder is gone.
class RememberedChecks {
  private readonly entries = new Map<string, { folder: vscode.WorkspaceFolder; pending: PendingCheck }>();

  constructor(private readonly pane: StatusPane) {}

  // began remembers the step an apply from code started, then looks at the status once: a step
  // that left no hole is checked at once, one with holes waits for the save.
  async began(folder: vscode.WorkspaceFolder, pending: PendingCheck): Promise<void> {
    const key = keyOf(folder, pending.root);
    this.entries.set(key, { folder, pending });
    await this.looked(key);
  }

  // saved looks at the steps remembered in the folder of the saved file, those whose hole files
  // include it and have none unsaved (see saveSettlesStep); a save elsewhere asks nothing.
  async saved(doc: vscode.TextDocument): Promise<void> {
    const folder = vscode.workspace.getWorkspaceFolder(doc.uri);
    if (!folder) return;
    const unsaved = vscode.workspace.textDocuments.filter(each => each.isDirty).map(each => relativeIn(folder, each.uri));
    const mine = [...this.entries].filter(([, entry]) => entry.folder.uri.toString() === folder.uri.toString()
      && saveSettlesStep(entry.pending, relativeIn(folder, doc.uri), unsaved));
    await Promise.all(mine.map(([key]) => this.looked(key)));
  }

  // looked asks the status of the remembered step's root and lets afterApplyFromCode decide:
  // the entry is forgotten before its check runs (so two saves at once run it once), or kept
  // while its holes are open. A stop is not said (a save is no moment for a warning) and forgets.
  private async looked(key: string): Promise<void> {
    const mine = this.entries.get(key);
    const server = mine && this.pane.serverOf(mine.folder, 'view');
    if (!mine || !server) return void this.entries.delete(key);
    const status = await askedStatus(server, [mine.pending.root, null], () => undefined);
    if (this.entries.get(key) !== mine) return;
    const { run, keep } = status ? afterApplyFromCode(mine.pending, status) : { run: undefined, keep: undefined };
    if (keep) this.entries.set(key, { folder: mine.folder, pending: keep });
    else this.entries.delete(key);
    if (run) await this.pane.runChecks(mine.folder, run.sequence, [run.step], run.root);
  }
}

// relativeIn is the file as a path from the folder's root with `/`, from both file system paths (so
// the case of a Windows drive letter does not matter).
function relativeIn(folder: vscode.WorkspaceFolder, uri: vscode.Uri): string {
  return relative(folder.uri.fsPath, uri.fsPath).split(sep).join('/');
}

function keyOf(folder: vscode.WorkspaceFolder, root: string): string {
  return `${folder.uri.toString()}|${root}`;
}

// `spellbook: not running in bistro; see the Output channel "Spellbook"`
function notRunningText(folder: vscode.WorkspaceFolder): string {
  return `spellbook: not running in ${folder.name}; see the Output channel "Spellbook"`;
}

// `spellbook: still starting in bistro; try again in a moment`
function stillStartingText(folder: vscode.WorkspaceFolder): string {
  return `spellbook: still starting in ${folder.name}; try again in a moment`;
}

function needsNewerText(): string {
  return 'spellbook: the next step needs spellbook 0.17 or newer; update it, then reload the window';
}

// `spellbook: the status failed: the server stopped`
function failedText(err: unknown): string {
  return `spellbook: the status failed: ${err instanceof Error ? err.message : String(err)}`;
}
