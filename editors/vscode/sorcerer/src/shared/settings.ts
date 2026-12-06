import type { Tool } from './tools';

// The part of VS Code's configuration a setting is read through: a setting's value at each
// level it can be set (user, workspace, workspace folder). `vscode.workspace.getConfiguration()`
// is one; the unit tests pass a stand-in.
export interface SettingsReader {
  inspect<T>(section: string): { globalValue?: T; workspaceValue?: T; workspaceFolderValue?: T } | undefined;
}

// settingOf is a tool's setting `key` under its new name, `sorcerer.<tool>.<key>`, when it is set
// at any level, else under the name the tool's own extension gave it, `<tool>.<key>`; it is
// undefined when neither is set, and the caller takes the default. At one name, the most specific
// level wins (a workspace folder's over the workspace's over the user's).
//
// Example: a user's settings.json with only `"scry.path": "/opt/scry"` gives `/opt/scry` for
// `settingOf(reader, 'scry', 'path')`; once `"sorcerer.scry.path": "/usr/bin/scry"` is set, at
// any level, that wins.
//
// The old name is read only while `package.json` declares it: delete the declaration and the
// read together. The declaration is what keeps an old `<tool>.path` machine-scoped and in
// `restrictedConfigurations`; an undeclared key has no scope, so a repository's
// `.vscode/settings.json` could then choose the program this extension runs
// (`package.test.ts` checks every read here against the manifest).
export function settingOf<T>(reader: SettingsReader, tool: Tool, key: string): T | undefined {
  return newSettingOf<T>(reader, tool, key) ?? valueOf<T>(reader, `${tool}.${key}`);
}

// newSettingOf is a setting that only ever had its new name, `sorcerer.<tool>.<key>`
// (`sorcerer.scry.enabled`): a `scry.enabled` that something else wrote is not read.
export function newSettingOf<T>(reader: SettingsReader, tool: Tool, key: string): T | undefined {
  return valueOf<T>(reader, `sorcerer.${tool}.${key}`);
}

function valueOf<T>(reader: SettingsReader, section: string): T | undefined {
  const levels = reader.inspect<T>(section);
  return levels?.workspaceFolderValue ?? levels?.workspaceValue ?? levels?.globalValue;
}
