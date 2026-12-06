import { homedir } from 'node:os';
import * as vscode from 'vscode';
import { type ConjureTestApi, startConjure, stopConjure } from './conjure/start';
import { type LackeyTestApi, startLackey, stopLackey } from './lackey/start';
import { type ScryTestApi, startScry, stopScry } from './scry/start';
import { candidates, find, isExecutable } from './shared/binary';
import { binDir } from './shared/download';
import { settingOf } from './shared/settings';
import type { Shared } from './shared/shared';
import { byTool, type Enabled, firstActivationSettings, oldExtensionRunning, type Tool, toolsToStart } from './shared/tools';
import { LastChange, registerUndoLast } from './shared/undoLast';
import { type SpellbookTestApi, startSpellbook, stopSpellbook } from './spellbook/start';

// What the end-to-end tests read: each tool's hooks, for the tools that started.
export interface SorcererTestApi {
  scry?: ScryTestApi;
  conjure?: ConjureTestApi;
  spellbook?: SpellbookTestApi;
  lackey?: LackeyTestApi;
}

// the globalState key set once the first activation has turned on the tools of the old
// extensions (see turnOnToolsOfOldExtensionsOnce)
const MIGRATED = 'sorcerer.migrated';
const UNINSTALL = 'Uninstall';

// activate starts the tools and returns the hooks of those that started:
// 1. on the first activation, each tool whose old extension is installed is turned on in the
//    user's settings;
// 2. each tool's start follows from `sorcerer.<tool>.enabled`, its binary and its old extension
//    (see toolsToStart);
// 3. the tools start in order, each on its own: one that fails is said and the others still
//    start; one whose old extension still runs starts nothing (its commands would be registered
//    twice) and says to uninstall the old one.
//
// `ctrl+m u` (`sorcerer.undoLast` and the three old ids) is registered whatever starts: it belongs
// to no one tool, and with none started it says there is nothing to undo.
export async function activate(context: vscode.ExtensionContext): Promise<SorcererTestApi> {
  await turnOnToolsOfOldExtensionsOnce(context);
  const api: SorcererTestApi = {};
  const shared: Shared = { lastChange: new LastChange(), isRunning: tool => api[tool] !== undefined };
  registerUndoLast(context, shared.lastChange);
  const binaries = byTool(tool => binaryOf(tool, context));
  const plan = toolsToStart(byTool(enabledOf), byTool(tool => binaries[tool] !== undefined), byTool(oldOneRunning));
  for (const { tool, start } of plan) {
    if (start === 'blockedByOldExtension') void sayOldExtensionRunning(tool);
    else if (start !== 'skip') Object.assign(api, { [tool]: startedOnItsOwn(tool, context, shared, binaries[tool]) });
  }
  return api;
}

export async function deactivate(): Promise<void> {
  await Promise.all([stopScry(), stopConjure(), stopSpellbook(), stopLackey()]);
}

// turnOnToolsOfOldExtensionsOnce writes `sorcerer.<tool>.enabled: "on"` to the user's settings for
// each tool whose old extension is installed (its stub, or the real one), the first time this
// extension activates, so a person who had scry keeps it and is offered its binary when none is
// found. A tool the user has set already is left as it is. A write that fails is said, and is
// tried again on the next activation.
async function turnOnToolsOfOldExtensionsOnce(context: vscode.ExtensionContext): Promise<void> {
  if (context.globalState.get(MIGRATED)) return;
  const settings = vscode.workspace.getConfiguration('sorcerer');
  const turnedOn = firstActivationSettings(byTool(tool => oldExtensionOf(tool) !== undefined));
  try {
    for (const [tool, value] of Object.entries(turnedOn)) {
      if (settings.inspect(`${tool}.enabled`)?.globalValue === undefined) {
        await settings.update(`${tool}.enabled`, value, vscode.ConfigurationTarget.Global);
      }
    }
    await context.globalState.update(MIGRATED, true);
  } catch (err) {
    void vscode.window.showWarningMessage(notTurnedOnText(err));
  }
}

// binaryOf is the tool's binary: `sorcerer.<tool>.path` (or its old name), else the first found
// of the usual places (see candidates), the last being where this extension downloads its own
// version; undefined when there is none.
function binaryOf(tool: Tool, context: vscode.ExtensionContext): string | undefined {
  const setting = settingOf<string>(vscode.workspace.getConfiguration(), tool, 'path') ?? '';
  const storage = binDir(context.globalStorageUri.fsPath, String(context.extension.packageJSON.version));
  return find(candidates(tool, setting, process.env, homedir(), process.platform, storage), isExecutable);
}

function enabledOf(tool: Tool): Enabled {
  return settingOf<Enabled>(vscode.workspace.getConfiguration(), tool, 'enabled') ?? 'whenInstalled';
}

function oldOneRunning(tool: Tool): boolean {
  return oldExtensionRunning(oldExtensionOf(tool));
}

// the tool's own extension from before the four became one: `sorcererdev.scry`, …
function oldExtensionOf(tool: Tool): vscode.Extension<unknown> | undefined {
  return vscode.extensions.getExtension(`sorcererdev.${tool}`);
}

// sayOldExtensionRunning says once that the old extension still runs, with a button that
// uninstalls it.
async function sayOldExtensionRunning(tool: Tool): Promise<void> {
  const answer = await vscode.window.showWarningMessage(oldExtensionRunningText(tool), UNINSTALL);
  if (answer === UNINSTALL) await vscode.commands.executeCommand('workbench.extensions.uninstallExtension', `sorcererdev.${tool}`);
}

// startedOnItsOwn starts the tool and returns its hooks; a start that throws is said, and gives
// undefined, so the tools after it still start.
function startedOnItsOwn(tool: Tool, context: vscode.ExtensionContext, shared: Shared, binary: string | undefined): SorcererTestApi[Tool] {
  try {
    return start(tool, context, shared, binary);
  } catch (err) {
    void vscode.window.showErrorMessage(didNotStartText(tool, err));
    return undefined;
  }
}

function start(tool: Tool, context: vscode.ExtensionContext, shared: Shared, binary: string | undefined): SorcererTestApi[Tool] {
  switch (tool) {
    case 'scry': return startScry(context, binary);
    case 'conjure': return startConjure(context, shared, binary);
    case 'spellbook': return startSpellbook(context, shared, binary);
    case 'lackey': return startLackey(context, shared, binary);
  }
}

// `Sorcerer: the old "Scry" extension is still running; uninstall it so scry does not run twice.`
function oldExtensionRunningText(tool: Tool): string {
  const name = tool[0].toUpperCase() + tool.slice(1);
  return `Sorcerer: the old "${name}" extension is still running; uninstall it so ${tool} does not run twice.`;
}

function didNotStartText(tool: Tool, err: unknown): string {
  return `Sorcerer: ${tool} did not start: ${errorText(err)}`;
}

function notTurnedOnText(err: unknown): string {
  return `Sorcerer: the tools of your old extensions could not be turned on in your settings (${errorText(err)}); set sorcerer.<tool>.enabled to "on" for each one you use.`;
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
