// The key list's pure part (no editor code, so node's test runner covers it): every key this
// extension binds, built from the manifest's own table of keys, so a key added to `package.json`
// is listed with no code. keyListCommand.ts shows it.

import { toolOfCommand } from './shared/tools';

// The part of the extension's `package.json` this file reads.
export interface Manifest {
  contributes: {
    commands: { command: string; title: string }[];
    keybindings: { command: string; key: string; mac?: string; when?: string }[];
  };
}

// One line of the list: a heading for a tool, or a key with what it does (and where, for a key
// that works in one place only) and the command it runs.
export type KeyListItem = { separator: string } | { label: string; description: string; command: string };

// The order the groups come in; a key whose command no tool owns is in `general`.
const GROUPS = ['general', 'scry', 'conjure', 'spellbook', 'lackey'] as const;
type Group = (typeof GROUPS)[number];

// The document of the test results, which its own keys (`r`, `f`, `x`, `q`, `⏎`) act in; `q` runs
// VS Code's own command, so only this says it is spellbook's.
const RESULTS_SCHEME = 'spellbook-tests';
// The spellbook generator window, a webview panel, which its own key (`ctrl+s`, Apply) acts in.
const GENERATOR_WINDOW = 'sorcerer.generate';

// keyListItems is the list, a heading for each tool in the order general, scry, conjure,
// spellbook, lackey, and under it that tool's keys in the order the manifest has them, each as it
// is pressed on `platform` (a key's `mac` chord on macOS). A tool with no key has no heading.
//
// Example: `ctrl+m w` for `scry.keys.why` ("Why is this flagged?") is under `scry` as
// `{ label: 'ctrl+m w', description: 'Why is this flagged?', command: 'scry.keys.why' }`; `r` in
// the test results is `Test again (in the test results)` under `spellbook`.
export function keyListItems(manifest: Manifest, platform: NodeJS.Platform): KeyListItem[] {
  const { commands, keybindings } = manifest.contributes;
  const titles = new Map(commands.map(c => [c.command, c.title]));
  return GROUPS.flatMap(group => {
    const keys = keybindings.filter(binding => groupOf(binding) === group).map(binding => ({
      label: (platform === 'darwin' ? binding.mac : undefined) ?? binding.key,
      description: describing(titles.get(binding.command) ?? titleFromId(binding.command), binding.when),
      command: binding.command,
    }));
    return keys.length > 0 ? [{ separator: group }, ...keys] : [];
  });
}

// groupOf is the tool a key belongs to: its command's tool (see toolOfCommand), else spellbook
// for a key of the test results, else `general`.
function groupOf(binding: { command: string; when?: string }): Group {
  return toolOfCommand(binding.command) ?? (binding.when?.includes(RESULTS_SCHEME) ? 'spellbook' : 'general');
}

// describing is the title, with where the key works after it when it works in one place only.
function describing(title: string, when: string | undefined): string {
  const where = whereText(when);
  return where ? `${title} (${where})` : title;
}

// lastWord is the last word of a view's id, in lower case.
//
// Example: `sorcerer.spellbookStatus` is `status`.
function lastWord(id: string): string {
  const name = id.split('.').pop() ?? id;
  return (name.match(/[A-Z]?[a-z0-9]+/g)?.pop() ?? name).toLowerCase();
}

// whereText says where a key works, from its `when`: nothing for a key that works in any editor,
// or anywhere but the terminal (which keeps ctrl+m for its shell).
//
// Example: `focusedView == 'sorcerer.spellbookStatus'` is `in the status view`.
function whereText(when: string | undefined): string {
  if (when === undefined || when === 'editorTextFocus' || when === '!terminalFocus') return '';
  if (when.includes(RESULTS_SCHEME)) return 'in the test results';
  if (when.includes(`activeWebviewPanelId == '${GENERATOR_WINDOW}'`)) return 'in the generator window';
  const view = /(?:focusedView|view) == '?([\w.]+)'?/.exec(when)?.[1];
  if (view) return `in the ${lastWord(view)} view`;
  return `when ${when}`;
}

// titleFromId is a title for a command the manifest does not contribute.
//
// Example: `workbench.action.closeActiveEditor` is `Close active editor`.
function titleFromId(command: string): string {
  const words = (command.split('.').pop() ?? command).replace(/([A-Z])/g, ' $1').toLowerCase();
  return words[0].toUpperCase() + words.slice(1);
}
