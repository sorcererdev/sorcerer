import * as vscode from 'vscode';
import { ExecuteCommandRequest, LanguageClient, type LanguageClientOptions, type ServerOptions, ShowMessageNotification } from 'vscode-languageclient/node';
import { registerCheck } from './checkCommand';
import { assetUrl, install, releaseBase, releaseSize, targetFor } from '../shared/download';
import { proxySourcesOf } from '../shared/proxy';
import { holeDecoration, placeholderLook, registerHoleMarks } from './holeMarks';
import { type GenerateTestApi, GenerateWindow } from './generatePanel';
import { holeStatus } from './holeSession';
import { registerHoles } from './holesCommand';
import { messagePlace } from './messages';
import { registerNext } from './nextCommand';
import { registerModelDocument } from './modelDocument';
import { type AskerOverrides, Askers, registerNew } from './newCommand';
import { type OfferEnding, remembered } from '../shared/offer';
import { PlanPreviews } from './planPreview';
import { registerRuleMarks } from './ruleMarks';
import { registerStatusView, type StatusTestApi } from './statusView';
import { registerTests, TEST_RUN_NOTIFICATION, type TestSupport } from './testCommands';
import type { Shared } from '../shared/shared';
import type { UndoBy } from '../shared/undoLast';

// The release's installer line for this platform, like conjure's.
export const INSTALL_LINE =
  process.platform === 'win32'
    ? 'powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-spellbook-installer.ps1 | iex"'
    : "curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-spellbook-installer.sh | sh";

// the globalState key holding the version whose offer ended in a way that is remembered (see
// remembered in offer.ts): no offer again until the next version
const ASKED = 'spellbook.declined';
const DOWNLOAD = 'Download';
const MYSELF = "I'll install it myself";

// one `spellbook lsp` per workspace folder, keyed by the folder's uri
const clients = new Map<string, LanguageClient>();
// told when a folder's server has started, so the status view can ask it
const clientStarted = new vscode.EventEmitter<vscode.WorkspaceFolder>();
// how spellbook's last change (a plan applied) is taken back by `ctrl+m u`: VS Code's own undo in
// each file it changed
const UNDO_BY: UndoBy = { tool: 'spellbook', gone: "spellbook's last change can no longer be undone" };
// the test results document and commands, once activated; each client's test notifications go to it
let tests: TestSupport | undefined;
// the binary the servers run, once found or downloaded; Spellbook: Check runs it too
let found: string | undefined;

// What activate returns: hooks for the end-to-end tests.
export interface SpellbookTestApi {
  // useAsker swaps parts of the Asker Spellbook: New asks with (the tests answer for the person)
  useAsker(overrides: AskerOverrides): void;
  // holeStatus is the hole session's status line, or undefined when none runs
  holeStatus(): string | undefined;
  // the status view's rows, and a promise that ends once the view has stopped asking
  status: StatusTestApi;
  // the generator window: post the page's events, read its view model, wait for it to settle
  generate: GenerateTestApi;
}

// clientFor is the running `spellbook lsp` of a workspace folder, or undefined when none runs
// there (the binary was not found, or it did not start).
export function clientFor(folder: vscode.WorkspaceFolder): LanguageClient | undefined {
  return clients.get(folder.uri.toString());
}

// binaryFound is the spellbook binary the extension runs, or undefined when none was found.
export function binaryFound(): string | undefined {
  return found;
}

function startFor(binary: string, folder: vscode.WorkspaceFolder, shared: Shared): void {
  const key = folder.uri.toString();
  if (clients.has(key) || folder.uri.scheme !== 'file') return;
  const server: ServerOptions = { command: binary, args: ['lsp'], options: { env: { ...process.env } } };
  const options: LanguageClientOptions = {
    documentSelector: [{ scheme: 'file', pattern: `${folder.uri.fsPath}/**` }],
    workspaceFolder: folder,
    initializationOptions: { handles: HANDLED },
    middleware: { workspace: { handleApplyEdit: shared.lastChange.handleApplyEdit(UNDO_BY) } },
  };
  const lc = new LanguageClient('spellbook', 'Spellbook', server, options);
  keepOwnCommands(lc);
  tests?.listen(lc);
  clients.set(key, lc);
  lc.start().then(() => { showMessagesInPlace(lc); clientStarted.fire(folder); }).catch(err => {
    clients.delete(key);
    void vscode.window.showErrorMessage(`spellbook did not start in ${folder.name}: ${String(err)}`);
  });
}

// keepOwnCommands stops the client from registering a server command under an id the extension
// registers itself. The client registers every command the server lists (a code action's
// `spellbook.open` runs through VS Code's registry); the server's `spellbook.check` (a sequence
// step's check) has the id of the extension's own Spellbook: Check, and `spellbook.next` (the
// lens) and `spellbook.open` (a generator's code action) the ids of the extension's own Next step
// and generator; a second registration
// of an id throws, which ended the client before it served anything.
function keepOwnCommands(lc: LanguageClient): void {
  const feature = lc.getFeature(ExecuteCommandRequest.method) as unknown as CommandRegistry;
  const register = feature.register.bind(feature);
  feature.register = data => register({
    ...data,
    registerOptions: { commands: data.registerOptions.commands.filter(command => !OWN_COMMANDS.includes(command)) },
  });
}

// the part of the client's executeCommand feature that is used here
interface CommandRegistry {
  register(data: { id: string; registerOptions: { commands: string[] } }): void;
}

// the notifications the server may send to this editor only when it says so at initialize
const HANDLED = [TEST_RUN_NOTIFICATION];

// the ids the extension registers that the server also lists (`spellbook.model`: the code action
// "what I read" runs it, and the extension shows the answer as a document)
const OWN_COMMANDS = ['spellbook.check', 'spellbook.model', 'spellbook.next', 'spellbook.open'];

// showMessagesInPlace takes over the server's `window/showMessage` from the language client: the
// line a save's sync says for each region file goes to the status bar (a save is not a moment
// for a notification); every other message is shown at its level, as the client would.
function showMessagesInPlace(lc: LanguageClient): void {
  lc.onNotification(ShowMessageNotification.type, ({ type, message }) => {
    const place = messagePlace(type, message);
    if (place === 'status') vscode.window.setStatusBarMessage(message, 10_000);
    else if (place === 'error') void vscode.window.showErrorMessage(message);
    else if (place === 'warning') void vscode.window.showWarningMessage(message);
    else void vscode.window.showInformationMessage(message);
  });
}

async function stopFor(folder: vscode.WorkspaceFolder): Promise<void> {
  const key = folder.uri.toString();
  const lc = clients.get(key);
  clients.delete(key);
  if (lc) await lc.stop().catch(() => undefined);
}

// startSpellbook starts `spellbook lsp` for each workspace folder with `binary`, the one activate
// found (see binaryOf in extension.ts); with none, it offers to download this extension's version
// of spellbook and starts once one is in place. The offer is not awaited: VS Code need not wait
// for the user.
export function startSpellbook(context: vscode.ExtensionContext, shared: Shared, binary: string | undefined): SpellbookTestApi {
  const look = holeDecoration(context);
  registerHoleMarks(context, look);
  registerRuleMarks(context);
  const previews = new PlanPreviews(placeholderLook(look));
  const askers = new Askers(previews);
  const window = new GenerateWindow(context, previews);
  const status = registerStatusView(context, clientFor, askers, shared, clientStarted.event, window);
  showStatusView();
  registerNew(context, clientFor, previews, askers, shared, () => status.pane.askSoon(), window);
  registerNext(context, clientFor, status.pane);
  registerCheck(context, binaryFound, installText);
  registerHoles(context, binaryFound, installText);
  tests = registerTests(context, clientFor);
  registerModelDocument(context, clientFor);
  const version = String(context.extension.packageJSON.version);
  const storage = context.globalStorageUri.fsPath;
  if (binary) serve(context, binary, shared);
  else void offerDownload(context, version, storage).then(downloaded => downloaded && serve(context, downloaded, shared));
  return { useAsker: overrides => askers.replace(overrides), holeStatus, status: status.test, generate: window.test };
}

// showStatusView shows the status view, which the manifest hides until spellbook starts: a view
// with no provider would say "There is no data provider registered that can provide view data".
function showStatusView(): void {
  void vscode.commands.executeCommand('setContext', 'sorcerer.spellbook.started', true);
}

// serve starts a server for every open folder and for each folder added later.
function serve(context: vscode.ExtensionContext, binary: string, shared: Shared): void {
  found = binary;
  for (const folder of vscode.workspace.workspaceFolders ?? []) startFor(binary, folder, shared);
  context.subscriptions.push(vscode.workspace.onDidChangeWorkspaceFolders(e => {
    for (const folder of e.added) startFor(binary, folder, shared);
    for (const folder of e.removed) void stopFor(folder);
  }));
}

// offerDownload offers to download spellbook of this extension's version, unless an earlier
// ending for this version is remembered (see remembered), and returns the installed binary, or
// undefined when nothing was installed.
async function offerDownload(context: vscode.ExtensionContext, version: string, storage: string): Promise<string | undefined> {
  if (context.globalState.get(ASKED) === version) return undefined;
  const { ending, binary } = await offered(version, storage);
  if (remembered(ending)) await context.globalState.update(ASKED, version);
  return binary;
}

// offered makes the offer and says how it ended:
// 1. a machine the release has no binary for, or a version with no release (a 404, which is
//    every version until spellbook is released), is told the install line instead; a size check
//    that fails otherwise is said;
// 2. otherwise the offer, with the archive's size; Download installs it, checked against its
//    sum; "I'll install it myself" shows the install line.
async function offered(version: string, storage: string): Promise<{ ending: OfferEnding; binary?: string }> {
  const target = targetFor(process.platform, process.arch);
  if (!target) {
    void vscode.window.showWarningMessage(noTargetText());
    return { ending: 'no target' };
  }
  let size: number | undefined;
  try {
    size = await releaseSize(assetUrl(releaseBase('spellbook', process.env), 'spellbook', version, target), proxySourcesOf(vscode.workspace.getConfiguration('http'), process.env));
  } catch (err) {
    void vscode.window.showWarningMessage(unreachableText(version, err));
    return { ending: 'unreachable' };
  }
  if (size === undefined) {
    void vscode.window.showWarningMessage(noReleaseText(version));
    return { ending: 'no release' };
  }
  const answer = await vscode.window.showInformationMessage(offerText(version, size), DOWNLOAD, MYSELF);
  if (answer === MYSELF) {
    void vscode.window.showInformationMessage(installText());
    return { ending: 'installing it myself' };
  }
  if (answer !== DOWNLOAD) return { ending: 'dismissed' };
  const binary = await downloaded(version, target, storage);
  return binary ? { ending: 'downloaded', binary } : { ending: 'download failed' };
}

// downloaded installs the binary under a progress notification; a failure (a sum that does
// not match, a cut-off download) is said with the install line, nothing runs, and the offer
// comes again on the next start.
async function downloaded(version: string, target: string, storage: string): Promise<string | undefined> {
  try {
    return await vscode.window.withProgress(
      { location: vscode.ProgressLocation.Notification, title: `Downloading spellbook ${version}` },
      () => install(releaseBase('spellbook', process.env), 'spellbook', version, target, storage, proxySourcesOf(vscode.workspace.getConfiguration('http'), process.env)),
    );
  } catch (err) {
    void vscode.window.showErrorMessage(`spellbook was not installed: ${errorText(err)}. ${installText()}`);
    return undefined;
  }
}

// `spellbook 0.1.0 is not installed. Download it (12 MB, from github.com/sorcererdev/sorcerer releases)?`
function offerText(version: string, bytes: number): string {
  const size = bytes > 0 ? `${Math.max(1, Math.round(bytes / 1_000_000))} MB, ` : '';
  return `spellbook ${version} is not installed. Download it (${size}from github.com/sorcererdev/sorcerer releases)?`;
}

export function installText(): string {
  return `Install spellbook with: ${INSTALL_LINE} (or cargo install sorcerer-spellbook), then reload the window.`;
}

function noTargetText(): string {
  return `spellbook has no prebuilt binary for ${process.platform} ${process.arch}; install it with: ${INSTALL_LINE} (or cargo install sorcerer-spellbook)`;
}

function noReleaseText(version: string): string {
  return `spellbook ${version} has no release to download. ${installText()}`;
}

function unreachableText(version: string, err: unknown): string {
  return `spellbook ${version} is not installed, and its release could not be reached (${errorText(err)}). ${installText()}`;
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export async function stopSpellbook(): Promise<void> {
  const all = [...clients.values()];
  clients.clear();
  await Promise.all(all.map(lc => lc.stop().catch(() => undefined)));
}
