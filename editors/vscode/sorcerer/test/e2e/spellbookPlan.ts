import * as assert from 'node:assert/strict';
import * as vscode from 'vscode';

// Answering spellbook's plan, for the suites that run Spellbook: New (spellbook's, and conjure's
// with spellbook on too).

// previewOpen says whether a tab still shows a plan preview (a document, or the right side of a
// diff).
export function previewOpen(): boolean {
  return vscode.window.tabGroups.all.some(g => g.tabs.some(t =>
    (t.input instanceof vscode.TabInputText && t.input.uri.scheme === 'spellbook-plan')
    || (t.input instanceof vscode.TabInputTextDiff && t.input.modified.scheme === 'spellbook-plan')));
}

// applyPlan answers the plan's pick with its first item (Apply), then waits at most 60 s for the
// command `done` to end. The pick opens only after the preview is shown, and an accept sent
// before it opens is lost, so the accept is sent again until the preview closes (the pick has
// answered). Each stage fails on its own, naming where it stopped.
export async function applyPlan(done: Thenable<unknown>, said: [string, string][]): Promise<void> {
  let ended = false;
  const command = Promise.resolve(done).finally(() => { ended = true; });
  command.catch(() => undefined);
  let accepts = 0;
  const deadline = Date.now() + 30_000;
  while (previewOpen() && !ended) {
    if (Date.now() > deadline) assert.fail(`the plan's pick did not answer ${accepts} accepts\nsaid: ${JSON.stringify(said)}`);
    await vscode.commands.executeCommand('workbench.action.acceptSelectedQuickOpenItem');
    accepts += 1;
    await new Promise(r => setTimeout(r, 500));
  }
  if (accepts > 1) console.log(`the plan's pick answered after ${accepts} accepts`);
  const endBy = Date.now() + 60_000;
  while (!ended) {
    if (Date.now() > endBy) assert.fail(`the command did not end after Apply\nsaid: ${JSON.stringify(said)}`);
    await new Promise(r => setTimeout(r, 200));
  }
  await command;
}
