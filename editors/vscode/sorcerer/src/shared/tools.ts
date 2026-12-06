// Which of the four tools start in a window, and how. This part is pure (no editor code, so
// node's test runner covers it); extension.ts reads the settings, the binaries and the old
// extensions, and starts what this says.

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
