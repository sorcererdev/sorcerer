import * as vscode from 'vscode';
import { type ConjureTestApi, startConjure, stopConjure } from './conjure/start';
import { type LackeyTestApi, startLackey, stopLackey } from './lackey/start';
import { type ScryTestApi, startScry, stopScry } from './scry/start';
import type { Shared, Tool } from './shared/shared';
import { LastChange, registerUndoLast } from './shared/undoLast';
import { type SpellbookTestApi, startSpellbook, stopSpellbook } from './spellbook/start';

// What the end-to-end tests read: each tool's hooks, for the tools that started.
export interface SorcererTestApi {
  scry?: ScryTestApi;
  conjure?: ConjureTestApi;
  spellbook?: SpellbookTestApi;
  lackey?: LackeyTestApi;
}

const TOOLS: readonly Tool[] = ['scry', 'conjure', 'spellbook', 'lackey'];

// activate starts each tool whose `sorcerer.<tool>.enabled` is not `off`, each as its own
// extension did, and returns the hooks of the tools it started.
export function activate(context: vscode.ExtensionContext): SorcererTestApi {
  const running = new Set<Tool>();
  const shared: Shared = { lastChange: new LastChange(), isRunning: tool => running.has(tool) };
  registerUndoLast(context, shared.lastChange);
  const api: SorcererTestApi = {};
  for (const tool of TOOLS.filter(tool => !isOff(tool))) {
    running.add(tool);
    Object.assign(api, { [tool]: start(tool, context, shared) });
  }
  return api;
}

export async function deactivate(): Promise<void> {
  await Promise.all([stopScry(), stopConjure(), stopSpellbook(), stopLackey()]);
}

function isOff(tool: Tool): boolean {
  return vscode.workspace.getConfiguration('sorcerer').get<string>(`${tool}.enabled`, 'whenInstalled') === 'off';
}

function start(tool: Tool, context: vscode.ExtensionContext, shared: Shared): SorcererTestApi[Tool] {
  switch (tool) {
    case 'scry': return startScry(context);
    case 'conjure': return startConjure(context, shared);
    case 'spellbook': return startSpellbook(context, shared);
    case 'lackey': return startLackey(context, shared);
  }
}
