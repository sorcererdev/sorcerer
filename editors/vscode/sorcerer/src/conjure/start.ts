import { homedir } from 'node:os';
import * as vscode from 'vscode';
import { LanguageClient, type LanguageClientOptions, type ServerOptions, State } from 'vscode-languageclient/node';
import { candidates, find, isExecutable } from '../shared/binary';
import { assetUrl, binDir, install, releaseBase, releaseSize, targetFor } from '../shared/download';
import { registerConjuredMarks } from './conjuredMarks';
import { Working } from '../shared/inline';
import { registerKeys } from './keyActions';
import { type OfferEnding, remembered } from '../shared/offer';
import type { Shared } from '../shared/shared';
import type { UndoBy } from '../shared/undoLast';
import { parseWorking, spelledAs, type WorkingUnit } from '../shared/working';

const INSTALL_LINE =
  process.platform === 'win32'
    ? 'powershell -ExecutionPolicy ByPass -c "irm https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-conjure-installer.ps1 | iex"'
    : "curl --proto '=https' --tlsv1.2 -LsSf https://github.com/sorcererdev/sorcerer/releases/latest/download/sorcerer-conjure-installer.sh | sh";

// the globalState key holding the version whose offer ended in a way that is remembered (see
// remembered in offer.ts): no offer again until the next version
const ASKED = 'conjure.declined';
const DOWNLOAD = 'Download';
const MYSELF = "I'll install it myself";

// one `conjure lsp` per workspace folder, keyed by the folder's uri
const clients = new Map<string, LanguageClient>();
// what each server is working on, drawn after the units' first lines
const workings = new Map<string, Working>();
// how conjure's last change is taken back by `ctrl+m u`: its own Undo on its mark
const UNDO_BY: UndoBy = { tool: 'conjure', title: 'conjure: Undo', markCode: 'change', gone: "conjure's last change can no longer be undone (its mark is gone)" };

// What the end-to-end tests read: what is drawn now and since the start.
export interface ConjureTestApi {
  drawn(): WorkingUnit[];
  everDrawn(): WorkingUnit[];
}

function startFor(binary: string, folder: vscode.WorkspaceFolder, shared: Shared): void {
  const key = folder.uri.toString();
  if (clients.has(key) || folder.uri.scheme !== 'file') return;
  const server: ServerOptions = { command: binary, args: ['lsp'], options: { env: { ...process.env } } };
  const options: LanguageClientOptions = {
    documentSelector: [{ scheme: 'file', pattern: `${folder.uri.fsPath}/**` }],
    workspaceFolder: folder,
    // tells the server this editor draws `sorcerer/working` (see Working)
    initializationOptions: { drawsWorking: true },
    middleware: { workspace: { handleApplyEdit: shared.lastChange.handleApplyEdit(UNDO_BY) } },
  };
  const lc = new LanguageClient('conjure', 'Conjure', server, options);
  clients.set(key, lc);
  const working = new Working();
  workings.set(key, working);
  lc.onNotification('sorcerer/working', params => working.show(spelledAs(parseWorking(params), spelledAsVsCode)));
  // a server that ends mid-work says no more: what it was working on is taken away
  lc.onDidChangeState(e => e.newState === State.Stopped && working.clear());
  lc.start().catch(err => {
    clients.delete(key);
    workings.get(key)?.dispose();
    workings.delete(key);
    void vscode.window.showErrorMessage(`conjure did not start in ${folder.name}: ${String(err)}`);
  });
}

async function stopFor(folder: vscode.WorkspaceFolder): Promise<void> {
  const key = folder.uri.toString();
  const lc = clients.get(key);
  clients.delete(key);
  if (lc) await lc.stop().catch(() => undefined);
  workings.get(key)?.dispose();
  workings.delete(key);
}

// startConjure starts `conjure lsp` for each workspace folder with the binary it finds (see
// candidates); with none, it offers to download this extension's version of conjure and starts
// once that is in place. The offer is not awaited: VS Code need not wait for the user.
export function startConjure(context: vscode.ExtensionContext, shared: Shared): ConjureTestApi {
  registerKeys(context);
  registerConjuredMarks(context);
  const version = String(context.extension.packageJSON.version);
  const storage = context.globalStorageUri.fsPath;
  const setting = vscode.workspace.getConfiguration('conjure').get<string>('path', '');
  const binary = find(candidates('conjure', setting, process.env, homedir(), process.platform, binDir(storage, version)), isExecutable);
  if (binary) serve(context, binary, shared);
  else void offerDownload(context, version, storage).then(downloaded => downloaded && serve(context, downloaded, shared));
  // for the end-to-end tests: what is drawn now
  return {
    drawn: () => [...workings.values()].flatMap(working => working.drawn()),
    everDrawn: () => [...workings.values()].flatMap(working => working.everDrawn()),
  };
}

// serve starts a server for every open folder and for each folder added later.
function serve(context: vscode.ExtensionContext, binary: string, shared: Shared): void {
  for (const folder of vscode.workspace.workspaceFolders ?? []) startFor(binary, folder, shared);
  context.subscriptions.push(vscode.workspace.onDidChangeWorkspaceFolders(e => {
    for (const folder of e.added) startFor(binary, folder, shared);
    for (const folder of e.removed) void stopFor(folder);
  }));
}

// offerDownload offers to download conjure of this extension's version, unless an earlier
// ending for this version is remembered (see remembered), and returns the installed binary, or
// undefined when nothing was installed.
async function offerDownload(context: vscode.ExtensionContext, version: string, storage: string): Promise<string | undefined> {
  if (context.globalState.get(ASKED) === version) return undefined;
  const { ending, binary } = await offered(version, storage);
  if (remembered(ending)) await context.globalState.update(ASKED, version);
  return binary;
}

// offered makes the offer and says how it ended:
// 1. a machine the release has no binary for, or a version with no release (a 404), is told
//    the install line instead; a size check that fails otherwise is said;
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
    size = await releaseSize(assetUrl(releaseBase('conjure', process.env), 'conjure', version, target));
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
      { location: vscode.ProgressLocation.Notification, title: `Downloading conjure ${version}` },
      () => install(releaseBase('conjure', process.env), 'conjure', version, target, storage),
    );
  } catch (err) {
    void vscode.window.showErrorMessage(`conjure was not installed: ${errorText(err)}. ${installText()}`);
    return undefined;
  }
}

// `conjure 0.1.0 is not installed. Download it (12 MB, from github.com/sorcererdev/sorcerer releases)?`
function offerText(version: string, bytes: number): string {
  const size = bytes > 0 ? `${Math.max(1, Math.round(bytes / 1_000_000))} MB, ` : '';
  return `conjure ${version} is not installed. Download it (${size}from github.com/sorcererdev/sorcerer releases)?`;
}

function installText(): string {
  return `Install conjure with: ${INSTALL_LINE} (or cargo install sorcerer-conjure), then reload the window.`;
}

function noTargetText(): string {
  return `conjure has no prebuilt binary for ${process.platform} ${process.arch}; install it with: cargo install sorcerer-conjure`;
}

function noReleaseText(version: string): string {
  return `conjure ${version} has no release to download. ${installText()}`;
}

function unreachableText(version: string, err: unknown): string {
  return `conjure ${version} is not installed, and its release could not be reached (${errorText(err)}). ${installText()}`;
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export async function stopConjure(): Promise<void> {
  const all = [...clients.values()];
  clients.clear();
  await Promise.all(all.map(lc => lc.stop().catch(() => undefined)));
  for (const working of workings.values()) working.dispose();
  workings.clear();
}

// spelledAsVsCode is a URI the server sent as VS Code spells a document's: the drawing finds its
// document by `uri.toString()`, and on Windows the server's `file:///C:/a.py` is VS Code's
// `file:///c%3A/a.py`.
function spelledAsVsCode(uri: string): string {
  return vscode.Uri.parse(uri).toString();
}
