import * as vscode from 'vscode';
import { keyListItems } from './keyList';

// registerKeyList makes Sorcerer: Show the keys (`sorcerer.keys`, `ctrl+m h`): every key of the
// extension in a quick pick, grouped by tool, from the manifest's own table of keys; choosing one
// runs it.
export function registerKeyList(context: vscode.ExtensionContext): void {
  context.subscriptions.push(vscode.commands.registerCommand('sorcerer.keys', () => showKeys(context)));
}

async function showKeys(context: vscode.ExtensionContext): Promise<void> {
  const items = keyListItems(context.extension.packageJSON, process.platform).map(item => 'separator' in item
    ? { label: item.separator, kind: vscode.QuickPickItemKind.Separator }
    : item);
  const picked = await vscode.window.showQuickPick(items, { placeHolder: 'Sorcerer keys: choose one to run it', matchOnDescription: true });
  if (!picked || !('command' in picked)) return;
  // a key that works in one place only (its description ends `(in the test results)`) would
  // run on whatever editor is active here, so it is explained instead
  const where = /\((in [^)]*|when [^)]*)\)$/.exec(picked.description)?.[1];
  if (where) void vscode.window.showInformationMessage(`${picked.label} works ${where}: press it there.`);
  else await vscode.commands.executeCommand(picked.command);
}
