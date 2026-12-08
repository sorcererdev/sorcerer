// Which of the four tools start in a window, and how. This part is pure (no editor code, so
// node's test runner covers it); extension.ts reads the settings, the binaries and the old
// extensions, and starts what this says.

import { undoLastCommands } from './lastChange';

// The four tools this extension runs.
export type Tool = 'scry' | 'conjure' | 'spellbook' | 'lackey';

// The order the tools start in.
export const TOOLS: readonly Tool[] = ['scry', 'conjure', 'spellbook', 'lackey'];

// byTool is one value for each tool, made by `valueOf`.
//
// Example: `byTool(tool => tool.length)` is `{ scry: 4, conjure: 7, spellbook: 9, lackey: 6 }`.
export function byTool<T>(valueOf: (tool: Tool) => T): Record<Tool, T> {
  return { scry: valueOf('scry'), conjure: valueOf('conjure'), spellbook: valueOf('spellbook'), lackey: valueOf('lackey') };
}

// `sorcerer.<tool>.enabled`: start the tool when its binary is found (`whenInstalled`, the
// default), start it and offer the download when it is not (`on`), or never (`off`).
export type Enabled = 'whenInstalled' | 'on' | 'off';

// How a tool starts: with the binary found (`run`), by offering to download its binary
// (`offerDownload`), not at all (`skip`), or not at all because the tool's own old extension is
// still running and would register the same commands (`blockedByOldExtension`).
export type Start = 'run' | 'offerDownload' | 'skip' | 'blockedByOldExtension';

// toolsToStart says how each tool starts, in the order they start.
//
// Example: scry's old extension still running, every tool `whenInstalled` and every binary found
// gives scry `blockedByOldExtension` and the other three `run`.
export function toolsToStart(enabled: Record<Tool, Enabled>, binaryFound: Record<Tool, boolean>,
  oldRunning: Record<Tool, boolean>): { tool: Tool; start: Start }[] {
  return TOOLS.map(tool => ({ tool, start: startOf(enabled[tool], binaryFound[tool], oldRunning[tool]) }));
}

// An old extension still running wins over everything, since VS Code refuses a command id that
// is registered twice and that would stop the whole activation.
function startOf(enabled: Enabled, binaryFound: boolean, oldRunning: boolean): Start {
  if (oldRunning) return 'blockedByOldExtension';
  if (enabled === 'off') return 'skip';
  if (binaryFound) return 'run';
  return enabled === 'on' ? 'offerDownload' : 'skip';
}

// An extension from before Sorcerer Tools that may still be installed: `id` is what VS Code knows
// it by, `name` how the user knows it.
export interface OldExtension {
  id: string;
  name: string;
}

// Sorcerer 0.17.0, the one extension before it was renamed Sorcerer Tools in 0.17.1 (the
// Marketplace keeps the name `sorcerer` for another publisher). It ran all four tools under the
// same command ids as this extension, its own `sorcerer.` ones among them. From 0.17.1 the id is
// a retired stub that runs nothing.
export const OLD_SORCERER: OldExtension = { id: 'sorcererdev.sorcerer', name: 'Sorcerer 0.17.0 (sorcererdev.sorcerer)' };

// ownOldExtension is the tool's own extension from before the four became one.
//
// Example: scry's is `{ id: 'sorcererdev.scry', name: 'the old "Scry" extension' }`.
export function ownOldExtension(tool: Tool): OldExtension {
  return { id: `sorcererdev.${tool}`, name: `the old "${tool[0].toUpperCase()}${tool.slice(1)}" extension` };
}

// What VS Code says of an installed extension, as much as is read here; `undefined` is one that
// is not installed.
type Installed = { packageJSON: { main?: string } } | undefined;

// oldExtensionsRunning is, for each tool, the extension from before Sorcerer Tools that still
// runs it, or undefined when none does. `installed` looks an extension up by its id, as
// `vscode.extensions.getExtension` does. Sorcerer 0.17.0 runs all four, so it is the answer for
// each tool when it runs; otherwise a tool's own old extension is, when it runs.
//
// Example: Sorcerer 0.17.0 installed gives OLD_SORCERER for all four tools; its 0.17.1 stub
// installed beside the real `sorcererdev.scry` 0.16 gives scry `sorcererdev.scry` and the other
// three undefined.
export function oldExtensionsRunning(installed: (id: string) => Installed): Record<Tool, OldExtension | undefined> {
  const sorcererRuns = oldExtensionRunning(installed(OLD_SORCERER.id));
  return byTool(tool => {
    if (sorcererRuns) return OLD_SORCERER;
    return oldExtensionRunning(installed(ownOldExtension(tool).id)) ? ownOldExtension(tool) : undefined;
  });
}

// oldExtensionRunning says whether an old extension is installed as the real thing. Its retired
// stub has no `main` and runs nothing, so it does not count (from 0.17.1 `sorcererdev.sorcerer`
// is such a stub; only 0.17.0 had a `main`); `undefined` is an extension that is not installed.
export function oldExtensionRunning(old: Installed): boolean {
  return old?.packageJSON.main !== undefined;
}

// oldSorcererRunning says whether Sorcerer 0.17.0 still runs. It registers every command id this
// extension has, not only the tools' (`sorcerer.undoLast`, `sorcerer.keys`, `sorcerer.checkSetup`
// too), and VS Code throws on a second registration, so this extension then registers nothing.
export function oldSorcererRunning(oldRunning: Record<Tool, OldExtension | undefined>): boolean {
  return TOOLS.some(tool => oldRunning[tool]?.id === OLD_SORCERER.id);
}

// oldExtensionsToTell is each old extension still running, once, with the tools it keeps from
// starting here, so the user is told of each extension once and not once for each tool.
//
// Example: Sorcerer 0.17.0 running gives one, `{ old: OLD_SORCERER, tools: ['scry', 'conjure',
// 'spellbook', 'lackey'] }`; the old Scry and Lackey extensions running give two.
export function oldExtensionsToTell(oldRunning: Record<Tool, OldExtension | undefined>): { old: OldExtension; tools: Tool[] }[] {
  const running = TOOLS.flatMap(tool => oldRunning[tool] ?? []);
  const distinct = running.filter((old, index) => running.findIndex(earlier => earlier.id === old.id) === index);
  return distinct.map(old => ({ old, tools: TOOLS.filter(tool => oldRunning[tool]?.id === old.id) }));
}

// oldExtensionRunningText is what the user is told, once, of an old extension still running.
// Updating it works as well as uninstalling it: its update is the retired stub, which runs
// nothing.
//
// Example: `Sorcerer: Sorcerer 0.17.0 (sorcererdev.sorcerer) is still running; update or
// uninstall it, then reload the window, so scry, conjure, spellbook and lackey do not run twice.`
export function oldExtensionRunningText(old: OldExtension, tools: readonly Tool[]): string {
  const verb = tools.length === 1 ? 'does' : 'do';
  return `Sorcerer: ${old.name} is still running; update or uninstall it, then reload the window, so ${listText(tools)} ${verb} not run twice.`;
}

// `scry`, `scry and lackey`, `scry, conjure and lackey`
function listText(tools: readonly Tool[]): string {
  return tools.length === 1 ? tools[0] : `${tools.slice(0, -1).join(', ')} and ${tools[tools.length - 1]}`;
}

// firstActivationSettings is what the first activation writes to the user's settings: `on` for
// each tool whose old extension is installed, so a person who had it keeps it and is offered
// its binary when none is found.
//
// Example: scry and spellbook installed gives `{ scry: 'on', spellbook: 'on' }`.
export function firstActivationSettings(oldInstalled: Record<Tool, boolean>): Partial<Record<Tool, 'on'>> {
  return Object.fromEntries(TOOLS.filter(tool => oldInstalled[tool]).map(tool => [tool, 'on' as const]));
}

// The start of the command ids that belong to each tool. The status view, the generator window
// and the test results are spellbook's, under `sorcerer.`.
const COMMAND_PREFIXES: Record<Tool, readonly string[]> = {
  scry: ['scry.'],
  conjure: ['conjure.'],
  spellbook: ['spellbook.', 'sorcerer.status.', 'sorcerer.generate.', 'sorcerer.tests.'],
  lackey: ['lackey.'],
};

// commandsOf is the tool's own ids among the `contributed` commands: those its start registers.
// The old `ctrl+m u` ids are left out, since they are registered whatever starts (see
// undoLastCommands).
//
// Example: for spellbook, `spellbook.new`, …, `sorcerer.status.show`, …, but not
// `spellbook.undoLast`.
export function commandsOf(tool: Tool, contributed: readonly string[]): string[] {
  const registeredWhateverStarts = undoLastCommands(byTool(() => false));
  return contributed.filter(command => toolOfCommand(command) === tool && !registeredWhateverStarts.includes(command));
}

// toolOfCommand is the tool a command id belongs to, by how the id starts, or undefined for an id
// of no one tool.
//
// Example: `sorcerer.status.show` is spellbook's; `sorcerer.keys` is no tool's.
export function toolOfCommand(command: string): Tool | undefined {
  return TOOLS.find(tool => COMMAND_PREFIXES[tool].some(prefix => command.startsWith(prefix)));
}

// notStartedCommands is each command that answers with why its tool is not running, with how
// that tool starts:
// - every command of a tool the plan skips, so a key or a palette entry of a tool that is off or
//   not installed says so, where VS Code would say only "command 'spellbook.new' not found";
// - of a tool blocked by its old extension, only the ids new in Sorcerer Tools (under `sorcerer.`,
//   such as the status view's). The old extension registers the rest itself, its manifest's and,
//   through its language client, its server's (all under the tool's name, `spellbook.next` among
//   them), and VS Code throws on a second registration, which would stop this activation.
//
// Example: scry skipped and spellbook blocked gives `{ tool: 'scry', command: 'scry.keys.why',
// start: 'skip' }` and the rest of scry's, then `sorcerer.status.show` and spellbook's other
// `sorcerer.` ids, none of its `spellbook.` ones.
export function notStartedCommands(plan: readonly { tool: Tool; start: Start }[], contributed: readonly string[]): { tool: Tool; command: string; start: Start }[] {
  return plan.flatMap(({ tool, start }) => {
    const answered = start === 'skip' ? commandsOf(tool, contributed)
      : start === 'blockedByOldExtension' ? commandsOf(tool, contributed).filter(command => command.startsWith(SORCERER_OWN)) : [];
    return answered.map(command => ({ tool, command, start }));
  });
}

// The start of the ids Sorcerer Tools added under its own name: no 0.16 extension registers one.
const SORCERER_OWN = 'sorcerer.';

// notStartedText is what a skipped tool's command says: a tool is skipped when it is off, or
// when it starts only once installed and its program was not found.
export function notStartedText(tool: Tool, enabled: Enabled): string {
  if (enabled === 'off') {
    return `Sorcerer: ${tool} is not running because sorcerer.${tool}.enabled is "off"; set it to "whenInstalled" or "on" and reload the window.`;
  }
  return `Sorcerer: ${tool} is not running because its program was not found; install it, or set sorcerer.${tool}.enabled to "on" to be offered the download, then reload the window.`;
}

// blockedText is what a command new in Sorcerer Tools says while its tool is blocked by its own
// old extension (while Sorcerer 0.17.0 runs, no command is registered here at all).
// Example: `Sorcerer: spellbook does not run here while the old "Spellbook" extension does;
// update or uninstall that extension, then reload the window.`
export function blockedText(tool: Tool): string {
  return `Sorcerer: ${tool} does not run here while ${ownOldExtension(tool).name} does; update or uninstall that extension, then reload the window.`;
}
