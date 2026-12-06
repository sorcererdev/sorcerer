import type { LastChange } from './undoLast';

// The four tools this extension runs.
export type Tool = 'scry' | 'conjure' | 'spellbook' | 'lackey';

// What the tools hold in common: the last change any of them landed (for `ctrl+m u`), and
// whether a tool runs in this window.
export interface Shared {
  lastChange: LastChange;
  isRunning(tool: Tool): boolean;
}
