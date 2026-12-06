import type { Tool } from './tools';
import type { LastChange } from './undoLast';

// What the tools hold in common: the last change any of them landed (for `ctrl+m u`), and
// whether a tool runs in this window.
export interface Shared {
  lastChange: LastChange;
  isRunning(tool: Tool): boolean;
}
