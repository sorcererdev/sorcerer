import * as vscode from 'vscode';
import { ExecuteCommandRequest } from 'vscode-languageclient/node';
import { folderHere, vscodeAsker } from './asker';
import { endText, holesOnEndLine, stopsInFile } from './holes';
import { startHoleSession } from './holeSession';
import { type ApplyReply, type Asker, type Given, newFlow, type Server, type Stop } from './newFlow';
import { windowOrPrompts } from './generateModel';
import type { GenerateWindow } from './generatePanel';
import { fileInHand } from './statusView';
import { SYNC } from './plan';
import { registerFix } from './fixCommand';
import { registerSync } from './syncCommand';
import { newSettingOf, settingOf } from '../shared/settings';
import type { Shared } from '../shared/shared';
import { BEFORE_SCHEME, PLAN_SCHEME, PlanPreviews } from './planPreview';
import type { LanguageClient } from 'vscode-languageclient/node';

// The end-to-end tests answer the questions themselves: what they replace of the real Asker.
export type AskerOverrides = Partial<Asker>;

// Askers make the Asker of a flow: VS Code's own, with what the tests replace of it. The New flow
// and the status view share one, so a test answers for both.
export class Askers {
  private overrides: AskerOverrides = {};

  constructor(private readonly previews: PlanPreviews) {}

  // for is the Asker of a flow in this folder.
  readonly for: AskerFor = folder => ({ ...vscodeAsker(this.previews, folder?.uri), ...this.overrides });

  // replace swaps parts of the Asker from now on (the tests).
  replace(overrides: AskerOverrides): void {
    this.overrides = overrides;
  }
}

// An Asker for a folder.
export type AskerFor = (folder: vscode.WorkspaceFolder | undefined) => Asker;

// registerNew makes Spellbook: New (`spellbook.new`, `ctrl+m g`), the commands that run its flow
// from a later step (a finding's fix, Spellbook: Sync) and the provider of the plan's preview
// documents. The command takes an optional `{ generator, inputs }` (a keybinding's
// args) that skips those questions. New opens the generator window (`window`) when it can (see
// generateIn). `shared` says whether conjure runs; `afterApply` is told when New has written
// files (the status view asks again).
export function registerNew(context: vscode.ExtensionContext, clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined,
  previews: PlanPreviews, askers: Askers, shared: Shared, afterApply: () => void, window: GenerateWindow): void {
  context.subscriptions.push(
    vscode.workspace.registerTextDocumentContentProvider(PLAN_SCHEME, previews),
    vscode.workspace.registerTextDocumentContentProvider(BEFORE_SCHEME, previews),
    vscode.commands.registerCommand('spellbook.new', (given?: Given) => newHere(clientFor, askers.for, shared, afterApply, window, given)),
  );
  registerFix(context, clientFor, askers.for, shared);
  registerSync(context, clientFor, askers.for, shared);
}

// newHere runs New against the spellbook server of the folder here, then finishes.
async function newHere(clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined, askerFor: AskerFor, shared: Shared,
  afterApply: () => void, window: GenerateWindow, given?: Given): Promise<void> {
  const folder = await folderHere();
  if (!folder) return;
  const asker = askerFor(folder);
  const reply = await generateIn(clientFor, folder, asker, window, given);
  if (!reply) return;
  afterApply();
  await finish(folder, reply, asker, (written, holes) => endText(written, holes, shared.isRunning('conjure')), shared);
}

// generateIn runs a generator in the folder and answers what the apply did (undefined when
// nothing was applied). It opens the generator window when the folder's server answers
// `spellbook.formEdit` and `sorcerer.spellbook.window` is on; otherwise, and for a fix or a
// sync (which keep their prompts), the questions come one at a time (flowIn).
export async function generateIn(clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined,
  folder: vscode.WorkspaceFolder, asker: Asker, window: GenerateWindow, given: Given = {}): Promise<ApplyReply | undefined> {
  const client = clientFor(folder);
  const prompts = () => flowIn(clientFor, folder, asker, given);
  if (!client || !windowWanted(client, given)) return prompts();
  return window.run({ folder, server: serverOf(client), given, here: fileInHand(folder), say: asker.say, fallBack: prompts });
}

function windowWanted(client: LanguageClient, given: Given): boolean {
  if (given.fix || given.generator === SYNC) return false;
  // the window is new in Sorcerer: its setting never had an old name
  const setting = newSettingOf<boolean>(vscode.workspace.getConfiguration(), 'spellbook', 'window') ?? true;
  return windowOrPrompts(client.initializeResult?.capabilities.executeCommandProvider?.commands, setting) === 'window';
}

// flowIn runs the New flow against the spellbook server of the folder, or says it is not
// running there.
export async function flowIn(clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined,
  folder: vscode.WorkspaceFolder, asker: Asker, given?: Given): Promise<ApplyReply | undefined> {
  const client = clientFor(folder);
  if (!client) {
    asker.say('warn', notRunningText(folder));
    return undefined;
  }
  return newFlow(serverOf(client), asker, given);
}

// serverOf sends the flow's commands to this folder's own client, never through VS Code's
// command registry, so with several folders the right project answers.
export function serverOf(client: LanguageClient): Server {
  return { run: (command, args) => client.sendRequest(ExecuteCommandRequest.type, { command, arguments: args }) };
}

// finish ends what New began, after the server has written the files and asked the editor to
// show the first hole:
// 1. with stops, `sorcerer.spellbook.holeSession` on and `sorcerer.spellbook.conjureHoles` off,
//    the first hole's file (once shown) becomes a hole session;
// 2. the end line is said always; with a session it counts no holes (the session says them);
// 3. with `sorcerer.spellbook.conjureHoles` on, conjure fills the first hole.
// The end line is `ended(written, holes)`: a fix says its own.
export async function finish(folder: vscode.WorkspaceFolder, reply: ApplyReply, asker: Asker,
  ended: (written: number, holes: number) => string, shared: Shared): Promise<void> {
  const settings = vscode.workspace.getConfiguration();
  const conjureHoles = settingOf<boolean>(settings, 'spellbook', 'conjureHoles') ?? false;
  const sessionWanted = (settingOf<boolean>(settings, 'spellbook', 'holeSession') ?? true) && !conjureHoles;
  const started = sessionWanted && (reply.stops ?? []).length > 0 && await holeSessionStarted(folder, reply.stops ?? [], reply.changed ?? [], shared.isRunning('conjure'));
  const holes = reply.holes.filter(hole => hole.source === 'placeholder').length;
  vscode.window.setStatusBarMessage(ended(reply.written.length, holesOnEndLine(started, holes)), 10_000);
  if (reply.first && conjureHoles) await conjureFirst(folder, reply.first, asker);
}

// holeSessionStarted waits up to 2 s for the editor of the first stop's file (the server asks
// VS Code to show it), opens it itself after that, and starts the session there unless the
// document has unsaved changes of its own (a file a fix changed is unsaved by then, and is not
// held back).
async function holeSessionStarted(folder: vscode.WorkspaceFolder, stops: Stop[], changed: string[], conjureRunning: boolean): Promise<boolean> {
  const { mine, others } = stopsInFile(stops);
  const uri = vscode.Uri.joinPath(folder.uri, ...mine[0].file.split('/'));
  const shown = await shownEditor(uri, 2000) ?? await openedAt(uri, mine[0]);
  if (!shown || (shown.document.isDirty && !changed.includes(mine[0].file))) return false;
  // the keys go to the focused editor, and the plan's pick had the focus last
  const editor = await vscode.window.showTextDocument(shown.document, { viewColumn: shown.viewColumn, preserveFocus: false });
  return startHoleSession(editor, mine, others, conjureRunning);
}

// shownEditor is the visible editor of the URI once there is one, or undefined after `ms`.
async function shownEditor(uri: vscode.Uri, ms: number): Promise<vscode.TextEditor | undefined> {
  const deadline = Date.now() + ms;
  for (;;) {
    // compared as strings: VS Code writes a Windows drive letter in lower case
    const editor = vscode.window.visibleTextEditors.find(e => e.document.uri.toString() === uri.toString());
    if (editor || Date.now() > deadline) return editor;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
}

async function openedAt(uri: vscode.Uri, stop: Stop): Promise<vscode.TextEditor | undefined> {
  const { start, end } = stop.range;
  const selection = new vscode.Range(start.line, start.character, end.line, end.character);
  return Promise.resolve(vscode.window.showTextDocument(uri, { selection })).catch(() => undefined);
}

// conjureFirst runs conjure's `conjure.conjure [uri, line]` on the first hole (line from 1),
// the command conjure's own client registered.
async function conjureFirst(folder: vscode.WorkspaceFolder, first: { file: string; line: number }, asker: Asker): Promise<void> {
  const uri = vscode.Uri.joinPath(folder.uri, ...first.file.split('/'));
  try {
    await vscode.commands.executeCommand('conjure.conjure', uri.toString(), first.line);
  } catch {
    asker.say('warn', 'spellbook: conjure is not running here');
  }
}

// `spellbook: not running in bistro; see the Output channel "Spellbook"`
function notRunningText(folder: vscode.WorkspaceFolder): string {
  return `spellbook: not running in ${folder.name}; see the Output channel "Spellbook"`;
}
