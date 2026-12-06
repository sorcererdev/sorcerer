import * as assert from 'node:assert/strict';
import * as vscode from 'vscode';
import type { SorcererTestApi } from '../../src/extension';

// the model suite: spellbook on a small project with a model.toml and one aggregate, `Workout`
describe('what spellbook read', () => {
  it('what_spellbook_read_opens_as_a_document_beside_the_code', async () => {
    await (vscode.extensions.getExtension('sorcererdev.sorcerer')!.activate() as Promise<SorcererTestApi>);
    const code = await vscode.window.showTextDocument(vscode.Uri.joinPath(vscode.workspace.workspaceFolders![0].uri, 'src/features/workouts/domain/workout.rs'));
    // the server starts after the extension: ask until it answers
    const deadline = Date.now() + 60_000;
    let shown: vscode.TextEditor | undefined;
    while (!shown && Date.now() < deadline) {
      await vscode.commands.executeCommand('spellbook.model', 'src/features/workouts/domain/workout.rs');
      shown = vscode.window.visibleTextEditors.find(e => e.document.uri.scheme === 'spellbook-model');
      if (!shown) await new Promise(r => setTimeout(r, 500));
    }
    assert.ok(shown, 'the document opened');
    assert.notEqual(shown.viewColumn, code.viewColumn, 'beside the code, not over it');
    const text = shown.document.getText();
    assert.match(text.split('\n')[0], /^Root\s+Workout\s+src\/features\/workouts\/domain\/workout\.rs$/);
    const lines = text.split('\n');
    const at = lines.indexOf('problems:');
    assert.ok(at > 0, 'the problems follow the lines');
    assert.match(lines[at + 1], /^ {2}Workout: Workout has no from_parts/);
  });
});
