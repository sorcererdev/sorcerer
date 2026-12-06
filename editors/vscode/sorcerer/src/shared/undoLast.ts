import { basename } from 'node:path';
import * as vscode from 'vscode';
import { type ApplyWorkspaceEditParams, type ApplyWorkspaceEditRequest, type ApplyWorkspaceEditResult, CancellationToken } from 'vscode-languageclient/node';
import { LAST_CHANGE, nearestLine, NOTHING_TO_UNDO, type Place, placesOf, undoneText, withLanded } from './lastChange';

// how long after an undo starts the server's edits are that undo, not a change of their own
const UNDO_WINDOW_MS = 5000;

// What undoing asks of the tool: the action titled `title` on its mark (a diagnostic of the
// tool's with code `markCode`) nearest the change, or, with no title, VS Code's own undo in each
// file the change touched.
export interface UndoBy {
  tool: 'conjure' | 'lackey' | 'spellbook';
  title?: string;
  markCode?: string;
  // what to say when the mark or its action is gone
  gone: string;
}

type ServerAction = vscode.Command | vscode.CodeAction;

// What the last change was: which tool landed it, and where.
interface Landed {
  by: UndoBy;
  places: Place[];
  versions: Map<string, number>;
}

// LastChange remembers the latest change each of the extension's servers landed (its edits
// through `workspace/applyEdit`), in the order they landed, says whose is the latest in the
// `sorcerer.lastChange` context, and undoes it on `ctrl+m u`. A lackey task lands many edits:
// each one moves the change to its latest place, and the task's mark is found nearest it.
// `ctrl+m u` takes back the latest change of all; the next `ctrl+m u` the latest change of the
// tool that changed the code before it.
//
// Example: conjure fills a function, then spellbook's New writes a file. The first `ctrl+m u`
// takes back spellbook's change, the second conjure's.
export class LastChange {
  // the changes that can be taken back, oldest first, at most one per tool (see withLanded)
  private landedChanges: Landed[] = [];
  // per tool, until when its server's edits are an undo it was asked for, not a change of its own
  private undoingUntil = new Map<string, number>();

  // handleApplyEdit is the language client's middleware for `workspace/applyEdit` of the server
  // of the tool `by`: the edit is applied as ever, then remembered when it landed.
  handleApplyEdit(by: UndoBy): (params: ApplyWorkspaceEditParams, next: ApplyWorkspaceEditRequest.HandlerSignature) => Promise<ApplyWorkspaceEditResult> {
    return async (params, next) => {
      // the client's next takes the params alone; the token is for its type
      const result = (await next(params, CancellationToken.None)) as ApplyWorkspaceEditResult;
      if (result?.applied) this.landed(by, placesOf(params.edit as never));
      return result;
    };
  }

  private landed(by: UndoBy, places: Place[]): void {
    if (places.length === 0) return;
    if (Date.now() < (this.undoingUntil.get(by.tool) ?? 0)) {
      this.undoingUntil.set(by.tool, Date.now() + UNDO_WINDOW_MS);
      return;
    }
    const versions = new Map(places.map(place => [place.uri, documentOf(place.uri)?.version ?? -1]));
    this.landedChanges = withLanded(this.landedChanges, { by, places, versions });
    this.sayWhoseIsLatest();
  }

  private sayWhoseIsLatest(): void {
    void vscode.commands.executeCommand('setContext', LAST_CHANGE, this.landedChanges.at(-1)?.by.tool);
  }

  // undo takes the latest change back and says whose it was; with none, it says so. A change
  // that cannot be taken back stays the latest, and the warning says why.
  async undo(): Promise<void> {
    const latest = this.landedChanges.at(-1);
    if (!latest) {
      vscode.window.setStatusBarMessage(NOTHING_TO_UNDO, 4000);
      return;
    }
    const undone = latest.by.title ? await this.undoByAction(latest, latest.by.title) : await this.undoInFiles(latest);
    if (!undone) return;
    this.landedChanges = this.landedChanges.filter(change => change !== latest);
    this.sayWhoseIsLatest();
    vscode.window.setStatusBarMessage(undoneText(latest.by.tool, basename(vscode.Uri.parse(undone.uri).fsPath), undone.line), 6000);
  }

  // the tool's own undo: the action titled TITLE on the mark nearest the change
  private async undoByAction(latest: Landed, title: string): Promise<Place | undefined> {
    const { by } = latest;
    for (const place of latest.places) {
      const uri = vscode.Uri.parse(place.uri);
      const marks = vscode.languages.getDiagnostics(uri)
        .filter(d => d.source === by.tool && codeOf(d) === by.markCode)
        .map(d => d.range.start.line);
      const line = nearestLine(marks, place.line);
      if (line === undefined) continue;
      const actions = await vscode.commands.executeCommand<ServerAction[]>(
        'vscode.executeCodeActionProvider', uri, new vscode.Range(line, 0, line, 0));
      const action = (actions ?? []).find(a => a.title === title);
      if (!action) continue;
      this.undoingUntil.set(by.tool, Date.now() + UNDO_WINDOW_MS);
      await run(action);
      return { uri: place.uri, line };
    }
    vscode.window.setStatusBarMessage(by.gone, 6000);
    return undefined;
  }

  // VS Code's own undo in each file, while the change is still that file's last edit
  private async undoInFiles(latest: Landed): Promise<Place | undefined> {
    const moved = latest.places.find(place => documentOf(place.uri)?.version !== latest.versions.get(place.uri));
    if (moved) {
      void vscode.window.showWarningMessage(`${latest.by.tool}'s last change is no longer the last edit of ${basename(vscode.Uri.parse(moved.uri).fsPath)}: undo it there`);
      return undefined;
    }
    for (const place of latest.places) {
      const document = documentOf(place.uri);
      if (!document) continue;
      await vscode.window.showTextDocument(document);
      await vscode.commands.executeCommand('undo');
    }
    return latest.places[0];
  }
}

// The commands `ctrl+m u` runs: `sorcerer.undoLast`, and the three ids the separate extensions
// had, which stay so a keybinding of a person's own that names one keeps working.
export const UNDO_LAST_COMMANDS = ['sorcerer.undoLast', 'conjure.keys.undoLast', 'spellbook.undoLast', 'lackey.keys.undoLast'];

// registerUndoLast makes the commands that take back whichever tool changed the code last. An id
// that is taken already is left to its owner: an old extension that still runs (0.16.x conjure,
// say) has registered its own `conjure.keys.undoLast`, and VS Code throws on a second
// registration, which would stop this activation.
export function registerUndoLast(context: vscode.ExtensionContext, last: LastChange): void {
  for (const command of UNDO_LAST_COMMANDS) {
    try {
      context.subscriptions.push(vscode.commands.registerCommand(command, () => last.undo()));
    } catch {
      // the old extension's command stays; `sorcerer.undoLast` (ctrl+m u) is this one's
    }
  }
}

function documentOf(uri: string): vscode.TextDocument | undefined {
  const wanted = vscode.Uri.parse(uri).toString();
  return vscode.workspace.textDocuments.find(doc => doc.uri.toString() === wanted);
}

function codeOf(d: vscode.Diagnostic): string | undefined {
  const code = typeof d.code === 'object' ? d.code.value : d.code;
  return code === undefined ? undefined : String(code);
}

// the server's actions are code actions that hold a command; a bare command is its own
async function run(action: ServerAction): Promise<void> {
  const command: vscode.Command | undefined = 'kind' in action || typeof action.command === 'object'
    ? (action as vscode.CodeAction).command : (action as vscode.Command);
  if (command) await vscode.commands.executeCommand(command.command, ...(command.arguments ?? []));
}
