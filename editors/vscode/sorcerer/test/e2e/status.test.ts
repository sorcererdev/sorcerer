import * as assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import * as vscode from 'vscode';
import type { SorcererTestApi } from '../../src/extension';
import type { StatusNode } from '../../src/spellbook/statusTree';

// until is the value of `look` once it is not undefined, polling for at most `ms`.
async function until<T>(what: string, look: () => T | undefined | Promise<T | undefined>, ms = 30_000): Promise<T> {
  const deadline = Date.now() + ms;
  for (;;) {
    const found = await look();
    if (found !== undefined) return found;
    if (Date.now() > deadline) assert.fail(`timed out waiting for ${what}`);
    await new Promise(r => setTimeout(r, 100));
  }
}

const ws = process.env.STATUS_E2E_WS!;
const ROOT_FILE = join(ws, 'src', 'features', 'workouts', 'domain', 'workout.rs');
const NOTES_FILE = join(ws, 'notes', 'workout.rs');

// Whether the editor shows the file. Compared as VS Code spells the path: it writes a Windows
// drive letter in lower case (`d:\\`), while a path made here has the letter as the system gives it.
function shows(editor: vscode.TextEditor | undefined, file: string): boolean {
  return editor?.document.uri.fsPath === vscode.Uri.file(file).fsPath;
}
const REVIEWED_FILE = join(ws, 'notes', 'workout.reviewed');
const HOLE_LINE = 'todo!("hole remember: write down what to remember")\n';

// the row's label and icon, and its children's
function shape(row: StatusNode): unknown {
  return [row.label, row.icon, row.children.map(shape)];
}

// The suite: run by the ubuntu and windows CI jobs and by hand (npm run test:e2e). The cases
// build on each other: the first generates step 1, the last ones work on what it wrote.
describe('status', () => {
  let api: NonNullable<SorcererTestApi['spellbook']>;
  const said: [string, string][] = [];
  const asked: string[] = [];

  before(async () => {
    api = (await vscode.extensions.getExtension('sorcererdev.sorcerer-tools')!.activate() as SorcererTestApi).spellbook!;
    // the person's answers: nothing is asked (the root is given), and the plan is applied
    api.useAsker({
      pickChoice: async input => { asked.push(input.name); return undefined; },
      askText: async input => { asked.push(input.name); return undefined; },
      showPlan: async () => 'apply',
      say: (level, text) => { said.push([level, text]); },
    });
  });

  it('ctrl_m_m_reveals_the_status_for_the_file_in_hand', async () => {
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(vscode.Uri.file(ROOT_FILE)));
    // the server starts with the window: ask until it answers
    const rows = await until('the status of Workout', async () => {
      await vscode.commands.executeCommand('sorcerer.status.show');
      await api.status.ready();
      return api.status.rows().length > 0 ? api.status.rows() : undefined;
    });
    assert.deepEqual(rows.map(row => row.label), ['1 Write notes', '2 Review']);
    assert.deepEqual(rows.map(row => row.icon), ['todo', 'todo']);
  });

  it('enter_on_a_form_step_opens_the_window_with_the_root_given', async () => {
    const step = api.status.rows()[0];
    const entering = vscode.commands.executeCommand('sorcerer.status.enter', step);
    await api.generate.settled();
    const plan = api.generate.viewModel()?.plan;
    assert.ok(plan && 'files' in plan && plan.files.length > 0, `the window has the step's plan: ${JSON.stringify(api.generate.viewModel())}`);
    await api.generate.post({ apply: true });
    await entering;
    await api.status.ready();
    assert.deepEqual(asked, [], `nothing was asked: ${JSON.stringify(said)}`);
    const [first] = api.status.rows();
    assert.equal(first.icon, 'half', JSON.stringify(api.status.rows().map(shape)));
    assert.deepEqual(first.children.filter(child => child.icon === 'hole').length, 1);
    // the apply left the first hole's file closed
    assert.equal(shows(vscode.window.activeTextEditor, NOTES_FILE), false);
  });

  it('a_click_on_a_hole_opens_its_file_at_the_placeholder', async () => {
    const hole = api.status.rows()[0].children.find(child => child.open);
    assert.ok(hole, 'the step has a hole row');
    await vscode.commands.executeCommand('sorcerer.status.enter', hole);
    const editor = await until('the notes file', () => shows(vscode.window.activeTextEditor, NOTES_FILE) ? vscode.window.activeTextEditor : undefined);
    const selected = editor.document.getText(editor.selection);
    assert.deepEqual([editor.selection.start.line, editor.selection.start.character], [1, 0]);
    assert.equal(selected, HOLE_LINE.trimEnd());
  });

  it('a_save_in_the_folder_asks_again_within_a_second', async () => {
    // fill the hole in the editor and save: the hole's row goes, and step 1 is done
    const doc = vscode.window.activeTextEditor!.document;
    const edit = new vscode.WorkspaceEdit();
    edit.replace(doc.uri, new vscode.Range(1, 0, 1, doc.lineAt(1).text.length), 'let remember = 1;');
    await vscode.workspace.applyEdit(edit);
    // counted before the save: the view's 300 ms wait starts at the save event, before save()
    // resolves, so a count read after it could already hold the ask
    const asksBefore = api.status.asksSent();
    await doc.save();
    // the save asks again within a second (the view waits 300 ms for more saves): the bound is
    // the client's own timer; how long the server then takes is the machine's, so the answer is
    // waited for after that
    await until('the ask after the save', () => api.status.asksSent() > asksBefore ? true : undefined, 1000);
    await api.status.ready();
    const drawn = api.status.rows();
    assert.ok(!drawn[0].children.some(child => child.icon === 'hole'), JSON.stringify(drawn.map(shape)));
    assert.equal(drawn[0].icon, 'done', JSON.stringify(drawn.map(shape)));
  });

  it('r_runs_the_check_and_the_row_shows_the_result', async () => {
    // step 2's file is there, so it waits only for its check
    await vscode.workspace.fs.writeFile(vscode.Uri.file(REVIEWED_FILE), new Uint8Array());
    await vscode.commands.executeCommand('sorcerer.status.refresh');
    await api.status.ready();
    const before = api.status.rows();
    assert.deepEqual(before.map(row => row.icon), ['done', 'half'], JSON.stringify(before.map(shape)));
    await vscode.commands.executeCommand('sorcerer.status.check', before[1]);
    await api.status.ready();
    assert.deepEqual(api.status.rows().map(row => row.icon), ['done', 'done'], JSON.stringify(api.status.rows().map(shape)));
  });
});

// Step 1 with a check, so the check after a step started from code can be seen run.
const SEQUENCE_FILE = join(ws, '.sorcerer', 'spellbook', 'sequences', 'notes.toml');

// the lens titles and arguments of the file's lenses, asked until the server has answered
async function lensesOf(file: string): Promise<vscode.CodeLens[]> {
  return until('the lenses of the root line', async () => {
    const lenses = await vscode.commands.executeCommand<vscode.CodeLens[]>('vscode.executeCodeLensProvider', vscode.Uri.file(file));
    return lenses.length > 0 ? lenses : undefined;
  });
}

// the next step: its lens, the lightbulb, the key. The cases build on each other: step 1 is
// started from the lens, its hole is found by the key, and the save that fills it checks it once.
describe('next', () => {
  let api: NonNullable<SorcererTestApi['spellbook']>;
  const asked: string[] = [];

  before(async () => {
    api = (await vscode.extensions.getExtension('sorcererdev.sorcerer-tools')!.activate() as SorcererTestApi).spellbook!;
    api.useAsker({
      pickChoice: async input => { asked.push(input.name); return undefined; },
      askText: async input => { asked.push(input.name); return undefined; },
      showPlan: async () => 'apply',
      say: () => undefined,
    });
    // start again from nothing written, with a check on step 1 and no hole session in the way
    await vscode.commands.executeCommand('workbench.action.closeAllEditors');
    for (const file of [NOTES_FILE, REVIEWED_FILE]) await vscode.workspace.fs.delete(vscode.Uri.file(file), { useTrash: false }).then(undefined, () => undefined);
    const sequence = new TextDecoder().decode(await vscode.workspace.fs.readFile(vscode.Uri.file(SEQUENCE_FILE)));
    const checked = sequence.replace('holes = "none" }\n', 'holes = "none" }\ncheck   = ["git", "--version"]\ntimeout = 30\n');
    await vscode.workspace.fs.writeFile(vscode.Uri.file(SEQUENCE_FILE), new TextEncoder().encode(checked));
    // a check is code the project runs: the changed config is trusted again
    execFileSync(process.env.STATUS_E2E_SPELLBOOK!, ['trust'], { cwd: ws });
    await vscode.workspace.getConfiguration('sorcerer').update('spellbook.holeSession', false, vscode.ConfigurationTarget.Workspace);
  });

  it('the_root_line_shows_the_next_step_lens', async () => {
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(vscode.Uri.file(ROOT_FILE)));
    const lenses = await lensesOf(ROOT_FILE);
    assert.deepEqual(lenses.map(lens => lens.range.start.line), [0, 0]);
    assert.deepEqual(lenses.map(lens => lens.command?.command), ['spellbook.next', 'spellbook.next']);
    assert.deepEqual(lenses.map(lens => lens.command?.arguments), [['Workout'], ['Workout', 'status']]);
    assert.equal(lenses[1].command?.title, 'steps');
    assert.match(lenses[0].command?.title ?? '', /Write notes/);
  });

  it('the_lightbulb_lists_the_next_step_first', async () => {
    const [lens] = await lensesOf(ROOT_FILE);
    const actions = await vscode.commands.executeCommand<vscode.CodeAction[]>(
      'vscode.executeCodeActionProvider', vscode.Uri.file(ROOT_FILE), new vscode.Range(0, 0, 0, 0));
    assert.ok(actions.length > 0, 'the lightbulb has actions');
    // a form is the server's own `spellbook.open`; the first spellbook action is the next step's
    const [first] = actions.filter(action => action.command?.command?.startsWith('spellbook.'));
    assert.equal(first.title, lens.command?.title);
    assert.equal(first.command?.command, 'spellbook.open');
  });

  it('next_from_the_lens_starts_the_generator_with_the_root_given', async () => {
    const [lens] = await lensesOf(ROOT_FILE);
    const running = vscode.commands.executeCommand(lens.command!.command, ...lens.command!.arguments!);
    // the form step opens the generator window with the root given, at its plan
    await api.generate.settled();
    const plan = api.generate.viewModel()?.plan;
    assert.ok(plan && 'files' in plan && plan.files.length > 0, `the window has the step's plan: ${JSON.stringify(api.generate.viewModel())}`);
    await api.generate.post({ apply: true });
    await running;
    await api.status.ready();
    assert.deepEqual(asked, [], 'the root was given: nothing is asked');
    await until('the notes file', async () => vscode.workspace.fs.stat(vscode.Uri.file(NOTES_FILE)).then(() => true, () => undefined));
    // the lens moves on from "Write notes" to the hole the apply left
    const moved = await until('the lens after the apply', async () => {
      const [now] = await lensesOf(ROOT_FILE);
      return now.command?.title !== lens.command?.title ? now : undefined;
    });
    assert.match(moved.command?.title ?? '', /1 hole open/);
  });

  it('next_on_a_hole_opens_it', async () => {
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(vscode.Uri.file(ROOT_FILE)));
    await vscode.commands.executeCommand('spellbook.next');
    const editor = await until('the notes file', () => shows(vscode.window.activeTextEditor, NOTES_FILE) ? vscode.window.activeTextEditor : undefined);
    assert.equal(editor.document.getText(editor.selection), HOLE_LINE.trimEnd());
  });

  it('the_save_that_fills_the_hole_checks_the_step_once', async () => {
    const doc = vscode.window.activeTextEditor!.document;
    const edit = new vscode.WorkspaceEdit();
    edit.replace(doc.uri, new vscode.Range(1, 0, 1, doc.lineAt(1).text.length), 'let remember = 1;');
    await vscode.workspace.applyEdit(edit);
    await doc.save();
    await until('step 1 checked and done', async () => {
      await api.status.ready();
      return api.status.rows()[0]?.icon === 'done' ? true : undefined;
    });
  });
});
