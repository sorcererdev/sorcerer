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

// oldExtensionRunning says whether one of the four separate extensions (`sorcererdev.scry`, …)
// is installed as the real thing. Its retired stub has no `main` and runs nothing, so it does
// not count; `undefined` is an extension that is not installed.
export function oldExtensionRunning(old: { packageJSON: { main?: string } } | undefined): boolean {
  return old?.packageJSON.main !== undefined;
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
// - of a tool blocked by its old extension, only the ids new in Sorcerer (under `sorcerer.`,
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

// The start of the ids Sorcerer added under its own name: no 0.16 extension registers one.
const SORCERER_OWN = 'sorcerer.';

// notStartedText is what a skipped tool's command says: a tool is skipped when it is off, or
// when it starts only once installed and its program was not found.
export function notStartedText(tool: Tool, enabled: Enabled): string {
  if (enabled === 'off') {
    return `Sorcerer: ${tool} is not running because sorcerer.${tool}.enabled is "off"; set it to "whenInstalled" or "on" and reload the window.`;
  }
  return `Sorcerer: ${tool} is not running because its program was not found; install it, or set sorcerer.${tool}.enabled to "on" to be offered the download, then reload the window.`;
}

// blockedText is what a command new in Sorcerer says while its tool is blocked by its old
// extension.
// Example: `Sorcerer: spellbook does not run here while the old "Spellbook" extension does;
// uninstall that extension, then reload the window.`
export function blockedText(tool: Tool): string {
  const name = tool[0].toUpperCase() + tool.slice(1);
  return `Sorcerer: ${tool} does not run here while the old "${name}" extension does; uninstall that extension, then reload the window.`;
}
