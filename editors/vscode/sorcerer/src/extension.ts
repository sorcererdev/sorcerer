import { homedir } from 'node:os';
import * as vscode from 'vscode';
import { type ConjureTestApi, startConjure, stopConjure } from './conjure/start';
import { type LackeyTestApi, startLackey, stopLackey } from './lackey/start';
import { type ScryTestApi, startScry, stopScry } from './scry/start';
import { candidates, find, isExecutable } from './shared/binary';
import { binDir } from './shared/download';
import { newSettingOf, settingOf } from './shared/settings';
import type { Shared } from './shared/shared';
import { undoLastCommands } from './shared/lastChange';
import { registerKeyList } from './keyListCommand';
import { registerCheckSetup } from './setupCheckCommand';
import {
  blockedText, byTool, type Enabled, firstActivationSettings, notStartedCommands, notStartedText, type OldExtension, oldExtensionRunningText,
  oldExtensionsRunning, oldExtensionsToTell, oldSorcererRunning, ownOldExtension, type Start, type Tool, toolsToStart,
} from './shared/tools';
import { LastChange, registerUndoLast } from './shared/undoLast';
import { type SpellbookTestApi, startSpellbook, stopSpellbook } from './spellbook/start';

// What the end-to-end tests read: each tool's hooks, for the tools that started, and what each
// `ctrl+m u` said (see LastChange.said).
export interface SorcererTestApi {
  scry?: ScryTestApi;
  conjure?: ConjureTestApi;
  spellbook?: SpellbookTestApi;
  lackey?: LackeyTestApi;
  undoSaid(): string[];
}

// the hooks of the tools that started
type ToolHooks = Omit<SorcererTestApi, 'undoSaid'>;

// the globalState key set once the first activation has turned on the tools of the old
// extensions (see turnOnToolsOfOldExtensionsOnce)
const MIGRATED = 'sorcerer.migrated';
const UNINSTALL = 'Uninstall';

// what activate returns when no tool started and no change can be undone
const NOTHING_STARTED: SorcererTestApi = { undoSaid: () => [] };

// activate starts the tools and returns the hooks of those that started:
// 1. on the first activation, each tool whose old extension is installed is turned on in the
//    user's settings;
// 2. each old extension that still runs (a tool's own, or Sorcerer 0.17.0, which runs all four)
//    is told once, with a button that uninstalls it (see oldExtensionsRunning);
// 3. while Sorcerer 0.17.0 runs, nothing else happens: it registers every id this extension
//    would, and VS Code refuses an id registered twice;
// 4. each tool's start follows from `sorcerer.<tool>.enabled`, its binary and its old extension
//    (see toolsToStart);
// 5. the tools start in order, each on its own: one that fails is said and the others still
//    start; one whose old extension still runs starts nothing (its commands would be registered
//    twice);
// 6. each command of a tool that is off or not installed says so, and how to turn it on; a
//    blocked tool's ids new in Sorcerer Tools say to update or uninstall the old extension (see
//    notStartedCommands).
//
// `ctrl+m u` (`sorcerer.undoLast`, and the old ids of the tools whose old extension does not run;
// see undoLastCommands) is registered whatever starts: it belongs to no one tool, and with none
// started it says there is nothing to undo.
export async function activate(context: vscode.ExtensionContext): Promise<SorcererTestApi> {
  await turnOnToolsOfOldExtensionsOnce(context);
  const oldExtensions = oldExtensionsRunning(id => vscode.extensions.getExtension(id));
  sayOldExtensionsRunning(oldExtensions);
  if (oldSorcererRunning(oldExtensions)) return NOTHING_STARTED;
  const binaries = byTool(tool => binaryOf(tool, context));
  const oldRunning = byTool(tool => oldExtensions[tool] !== undefined);
  const enabled = byTool(enabledOf);
  const plan = toolsToStart(enabled, byTool(tool => binaries[tool] !== undefined), oldRunning);
  const shared: Shared = { lastChange: new LastChange(), isRunning: tool => startsHere(plan, tool) };
  registerUndoLast(context, shared.lastChange, undoLastCommands(oldRunning));
  registerKeyList(context);
  registerCheckSetup(context, { starts: plan, binaries });
  const hooks = plan.reduce((started, step) => ({ ...started, ...startedStep(step, context, shared, binaries[step.tool]) }), {});
  registerNotStarted(context, notStartedCommands(plan, contributedCommands(context)), enabled);
  return { ...hooks, undoSaid: () => shared.lastChange.said() };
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
  const turnedOn = firstActivationSettings(byTool(tool => vscode.extensions.getExtension(ownOldExtension(tool).id) !== undefined));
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

// sayOldExtensionsRunning says, once for each old extension that still runs, which tools it keeps
// from starting here (see oldExtensionsToTell).
function sayOldExtensionsRunning(running: Record<Tool, OldExtension | undefined>): void {
  for (const { old, tools } of oldExtensionsToTell(running)) void sayOldExtensionRunning(old, tools);
}

// sayOldExtensionRunning says that the old extension still runs, with a button that uninstalls
// it. The installed copy may already be the retired stub, its update waiting for a reload; the
// stub only depends on this extension (it is no pack, whose members VS Code would uninstall with
// it), so uninstalling it leaves Sorcerer Tools installed. VS Code refuses to uninstall an
// extension another one depends on (Sorcerer 0.17.0 while its tool stubs of 0.17.0 are still
// there), and that refusal is said rather than lost.
async function sayOldExtensionRunning(old: OldExtension, tools: Tool[]): Promise<void> {
  const answer = await vscode.window.showWarningMessage(oldExtensionRunningText(old, tools), UNINSTALL);
  if (answer !== UNINSTALL) return;
  try {
    await vscode.commands.executeCommand('workbench.extensions.uninstallExtension', old.id);
  } catch (err) {
    void vscode.window.showErrorMessage(notUninstalledText(old, err));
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

// `sorcerer.<tool>.enabled` had no old name: only the new one is read
function enabledOf(tool: Tool): Enabled {
  return newSettingOf<Enabled>(vscode.workspace.getConfiguration(), tool, 'enabled') ?? 'whenInstalled';
}

// startsHere says whether the plan starts the tool in this window (it runs, or offers its
// download).
function startsHere(plan: { tool: Tool; start: Start }[], tool: Tool): boolean {
  const start = plan.find(step => step.tool === tool)?.start;
  return start === 'run' || start === 'offerDownload';
}

// startedStep carries out one step of the plan and gives the hooks of the tool it started: a
// blocked or skipped tool does nothing here (its commands are answered by registerNotStarted).
function startedStep({ tool, start }: { tool: Tool; start: Start }, context: vscode.ExtensionContext, shared: Shared,
  binary: string | undefined): ToolHooks {
  if (start !== 'run' && start !== 'offerDownload') return {};
  return { [tool]: startedOnItsOwn(tool, context, shared, binary) };
}

// startedOnItsOwn starts the tool and returns its hooks; a start that throws is said, and gives
// undefined, so the tools after it still start.
function startedOnItsOwn(tool: Tool, context: vscode.ExtensionContext, shared: Shared, binary: string | undefined): ToolHooks[Tool] {
  try {
    return start(tool, context, shared, binary);
  } catch (err) {
    void vscode.window.showErrorMessage(didNotStartText(tool, err));
    return undefined;
  }
}

function start(tool: Tool, context: vscode.ExtensionContext, shared: Shared, binary: string | undefined): ToolHooks[Tool] {
  switch (tool) {
    case 'scry': return startScry(context, binary);
    case 'conjure': return startConjure(context, shared, binary);
    case 'spellbook': return startSpellbook(context, shared, binary);
    case 'lackey': return startLackey(context, shared, binary);
  }
}

// registerNotStarted answers each command of a tool that is not started with why it is not, and
// how to turn it on (a blocked tool's: uninstall the old extension).
function registerNotStarted(context: vscode.ExtensionContext, commands: { tool: Tool; command: string; start: Start }[],
  enabled: Record<Tool, Enabled>): void {
  for (const { tool, command, start } of commands) {
    const text = start === 'blockedByOldExtension' ? blockedText(tool) : notStartedText(tool, enabled[tool]);
    context.subscriptions.push(vscode.commands.registerCommand(command, () => vscode.window.showInformationMessage(text)));
  }
}

// the ids of every command this extension's manifest contributes
function contributedCommands(context: vscode.ExtensionContext): string[] {
  return (context.extension.packageJSON.contributes.commands as { command: string }[]).map(contributed => contributed.command);
}

// `Sorcerer: Sorcerer 0.17.0 (sorcererdev.sorcerer) was not uninstalled (…); uninstall it from the Extensions view.`
function notUninstalledText(old: OldExtension, err: unknown): string {
  return `Sorcerer: ${old.name} was not uninstalled (${errorText(err)}); uninstall it from the Extensions view.`;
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
