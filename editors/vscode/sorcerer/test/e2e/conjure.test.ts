import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import * as vscode from 'vscode';
import type { SorcererTestApi } from '../../src/extension';
import { applyPlan } from './spellbookPlan';

// until is the value of `look` once it is not undefined, polling for at most `ms`.
async function until<T>(what: string, look: () => T | undefined | Promise<T | undefined>, ms = 20_000): Promise<T> {
  const deadline = Date.now() + ms;
  for (;;) {
    const found = await look();
    if (found !== undefined) return found;
    if (Date.now() > deadline) assert.fail(`timed out waiting for ${what}`);
    await new Promise(r => setTimeout(r, 200));
  }
}

// the code action titled TITLE on LINE (from 0) of URI
async function actionTitled(uri: vscode.Uri, title: string, line = 0): Promise<vscode.CodeAction | undefined> {
  // a request made before the server is up is cancelled: ask again
  const actions = await Promise.resolve(vscode.commands.executeCommand<vscode.CodeAction[]>(
    'vscode.executeCodeActionProvider', uri, new vscode.Range(line, 0, line, 0))).catch(() => undefined);
  return (actions ?? []).find(a => a.title === title);
}

async function run(action: vscode.CodeAction): Promise<void> {
  assert.ok(action.command, `${action.title} is a command`);
  await vscode.commands.executeCommand(action.command.command, ...(action.command.arguments ?? []));
}

// whatConjureKept is the project's change records and the Problems the run ended with, for a
// failure message: what the server decided when the change did not land.
function whatConjureKept(ws: string): string {
  try {
    return readFileSync(join(ws, '.sorcerer', 'state', 'conjure', 'changes.jsonl'), 'utf8');
  } catch {
    return 'no change was recorded';
  }
}

// messagesSaid is what the extension and its servers say from now on (busy, not trusted, …), for
// a failure message; nothing is shown.
function messagesSaid(): string[] {
  const said: string[] = [];
  for (const name of ['showInformationMessage', 'showWarningMessage', 'showErrorMessage'] as const) {
    (vscode.window as unknown as Record<string, unknown>)[name] = (text: string) => {
      said.push(text);
      return Promise.resolve(undefined);
    };
  }
  return said;
}

// conjureFills runs Conjure here on a.py's first line and waits for the change and its mark.
async function conjureFills(uri: vscode.Uri, said: string[]): Promise<void> {
  const doc = await vscode.workspace.openTextDocument(uri);
  await vscode.window.showTextDocument(doc);
  await run(await until('the Conjure here action', () => actionTitled(uri, 'Conjure here')));
  await until('conjure\'s change and its mark', () => (doc.getText().includes('return x + 1')
    && vscode.languages.getDiagnostics(uri).some(d => d.source === 'conjure') ? true : undefined), 60_000)
    .catch(err => { throw new Error(`${String(err)}\nsaid: ${JSON.stringify(said)}`); });
}

// spellbookNotes runs Spellbook: New with the suite's `note` generator, its note `tidy`, applies
// the plan, and waits for the line in b.py's buffer. b.py is open first: spellbook lands a
// change in the editor (where it can be undone) only in a file the editor has open, and writes
// any other to disk.
async function spellbookNotes(api: NonNullable<SorcererTestApi['spellbook']>, b: vscode.Uri): Promise<void> {
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(b));
  const said: [string, string][] = [];
  const answers: Record<string, unknown> = {
    pickGenerator: async (gs: { id: string }[]) => gs.find(g => g.id === 'note'),
    askText: async () => 'tidy',
    say: (level: string, text: string) => { said.push([level, text]); },
  };
  api.useAsker(answers);
  const done = vscode.commands.executeCommand('spellbook.new');
  await until('the diff of the plan', () => vscode.window.tabGroups.all.flatMap(g => g.tabs)
    .find(t => t.input instanceof vscode.TabInputTextDiff && t.input.modified.scheme === 'spellbook-plan'), 60_000)
    .catch(err => { throw new Error(`${String(err)}\nsaid: ${JSON.stringify(said)}`); });
  await applyPlan(done, said);
  assert.deepEqual(said, []);
  await until('the note in b.py', () => (textOf(b)?.includes('notes.append("tidy")') ? true : undefined), 30_000);
}

// the text of URI's open document, or undefined when it is not open
function textOf(uri: vscode.Uri): string | undefined {
  return vscode.workspace.textDocuments.find(d => d.uri.toString() === uri.toString())?.getText();
}

// The fake-claude suite: run by the ubuntu and windows CI jobs and by hand (npm run test:e2e).
describe('conjure (fake claude)', () => {
  it('Conjure here lands in the buffers, marks the changed line, and Undo puts it back, within 20 s', async () => {
    const said = messagesSaid();
    const api = (await vscode.extensions.getExtension('sorcererdev.sorcerer-tools')!.activate() as SorcererTestApi).conjure!;
    const ws = process.env.CONJURE_E2E_WS!;
    const uri = vscode.Uri.file(join(ws, 'a.py'));
    const doc = await vscode.workspace.openTextDocument(uri);
    await vscode.window.showTextDocument(doc);

    // the server answers the code actions once it is up
    const conjure = await until('the Conjure here action', () => actionTitled(uri, 'Conjure here'));
    await run(conjure);

    await until('the new text in the buffer', () => (doc.getText().includes('return x + 1') ? true : undefined), 60_000)
      .catch(err => { throw new Error(`${String(err)}\n${whatConjureKept(ws)}\nmarks: ${JSON.stringify(vscode.languages.getDiagnostics(uri).map(d => d.message))}\nsaid: ${JSON.stringify(said)}`); });
    // the unit being written had the grey text after its first line, and it is gone now
    assert.deepEqual(api.everDrawn().map(u => [vscode.Uri.parse(u.uri).toString(), u.line, u.text]), [[uri.toString(), 0, '\u27f3 conjure: writing\u2026']]);
    await until('the text taken away', () => (api.drawn().length === 0 ? true : undefined));
    assert.equal(readFileSync(join(ws, 'a.py'), 'utf8'), 'def f(x):\n    pass\n', 'nothing was saved: the disk still says pass');
    // compared as URIs: VS Code writes a Windows drive letter in lower case
    const testUri = vscode.Uri.file(join(ws, 'a__test.py')).toString();
    const testDoc = await until('the test file open',
      () => vscode.workspace.textDocuments.find(d => d.uri.toString() === testUri))
      .catch(err => { throw new Error(`${String(err)}\nexpected ${testUri}\nopen: ${vscode.workspace.textDocuments.map(d => d.uri.toString()).join(' ')}`); });
    assert.match(testDoc.getText(), /def test_f\(\):/);
    const marks = await until('the mark',
      () => {
        const found = vscode.languages.getDiagnostics(uri).filter(d => d.source === 'conjure');
        return found.length > 0 ? found : undefined;
      });
    // the mark sits on the first changed line of the file: `pass` became `return x + 1`
    assert.equal(marks[0].range.start.line, 1);
    assert.match(marks[0].message, /^conjured: fill f · /);

    const undo = await until('the Undo action', () => actionTitled(uri, 'conjure: Undo', 1))
      .catch(err => { throw new Error(`${String(err)}\nmarks: ${JSON.stringify(vscode.languages.getDiagnostics().flatMap(([, ds]) => ds.map(d => d.message)))}\nsaid: ${JSON.stringify(said)}\n${whatConjureKept(ws)}`); });
    await run(undo);
    await until('the buffer back at pass', () => (doc.getText() === 'def f(x):\n    pass\n' ? true : undefined));
  });

  it('one_ctrl_m_u_undoes_the_latest_change_whichever_tool_made_it', async () => {
    const said = messagesSaid();
    const sorcerer = await vscode.extensions.getExtension('sorcererdev.sorcerer-tools')!.activate() as SorcererTestApi;
    const ws = process.env.CONJURE_E2E_WS!;
    const a = vscode.Uri.file(join(ws, 'a.py'));
    const b = vscode.Uri.file(join(ws, 'b.py'));
    await conjureFills(a, said);
    await spellbookNotes(sorcerer.spellbook!, b);

    // the first ctrl+m u takes back spellbook's change: it says so, and b.py loses the note
    await vscode.commands.executeCommand('sorcerer.undoLast');
    assert.deepEqual(sorcerer.undoSaid().map(line => line.replace(/:\d+\)$/, ')')), ["undo: spellbook's last change (b.py)"]);
    await spellbooksUndoLanded(b);
    assert.ok(textOf(a)?.includes('return x + 1'), 'the first ctrl+m u leaves conjure\'s change');

    // the second takes back conjure's
    await vscode.commands.executeCommand('sorcerer.undoLast');
    await until('a.py back at pass', () => (textOf(a) === 'def f(x):\n    pass\n' ? true : undefined), 20_000)
      .catch(err => { throw new Error(`${String(err)}\na.py: ${JSON.stringify(textOf(a))}\nsaid: ${JSON.stringify(said)}`); });
    assert.deepEqual(sorcerer.undoSaid().slice(1), ["undo: conjure's last change (a.py:2)"]);
  });
});

// spellbooksUndoLanded waits for b.py's buffer to lose the note. Spellbook's change is taken back
// by VS Code's own `undo`, which acts on the focused window only. Whether a window has the keyboard
// is up to the desktop, not the extension: a locked screen by hand, or on CI an Xvfb with no window
// manager or a later VS Code of the same job, may leave it without. Such a window logs and skips
// only this check; `undoSaid` above has already proved which tool each ctrl+m u chose, in order.
async function spellbooksUndoLanded(b: vscode.Uri): Promise<void> {
  if (!vscode.window.state.focused) {
    console.log(noFocusText());
    return;
  }
  await until('b.py back without the note', () => (textOf(b) === 'notes = []\n' ? true : undefined), 5000);
}

function noFocusText(): string {
  return 'the window has no keyboard focus: b.py is not checked (the undo order is)';
}
