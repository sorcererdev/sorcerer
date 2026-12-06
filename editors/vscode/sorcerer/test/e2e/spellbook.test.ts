import * as assert from 'node:assert/strict';
import { copyFileSync, existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as vscode from 'vscode';
import type { SorcererTestApi } from '../../src/extension';
import type { PageEdit } from '../../src/spellbook/generateEdits';
import type { ViewModel } from '../../src/spellbook/generateModel';
import { applyPlan, previewOpen } from './spellbookPlan';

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

const ws = process.env.SPELLBOOK_E2E_WS!;
const COMMANDS = join(ws, 'src', 'bistro', 'booking', 'commands');
const PLANTED = join(COMMANDS, 'create_booking.py');
const WRITTEN = join(COMMANDS, 'cancel_table.py');
const EXPORTS = join(COMMANDS, '__init__.py');

// The person's answers to Spellbook: New: the command generator, `cancel_table` typed (bistro
// has one app and one service, taken without asking). The plan is shown by the real preview.
function answers(said: [string, string][], asked: string[]): Record<string, unknown> {
  return {
    pickGenerator: async (gs: { id: string }[]) => gs.find(g => g.id === 'command'),
    pickChoice: async (input: { name: string }) => { asked.push(input.name); return undefined; },
    askText: async (input: { name: string }) => { asked.push(input.name); return 'cancel_table'; },
    say: (level: string, text: string) => { said.push([level, text]); },
  };
}

// the row (from 0) of the first line of DOC that contains TEXT
function rowOf(doc: vscode.TextDocument, text: string): number {
  return rowOfText(doc.getText(), text);
}

function rowOfText(whole: string, text: string): number {
  const row = whole.split(/\r?\n/).findIndex(line => line.includes(text));
  assert.ok(row >= 0, `${text} is in the file`);
  return row;
}

// windowSetting turns the generator window on or off for the workspace (read at each New).
async function windowSetting(on: boolean): Promise<void> {
  await vscode.workspace.getConfiguration('sorcerer.spellbook').update('window', on, vscode.ConfigurationTarget.Workspace);
}

// the plan's lines in the window, or the sentence it stopped with
function planLines(view: ViewModel | undefined): string[] {
  const plan = view?.plan;
  if (!plan) return [];
  return 'stop' in plan ? [plan.stop] : plan.files.map(file => file.line);
}

// spellbook diagnostics of URI
function spellbookMarks(uri: vscode.Uri): vscode.Diagnostic[] {
  return vscode.languages.getDiagnostics(uri).filter(d => d.source === 'spellbook');
}

// The suite: run by the ubuntu and windows CI jobs and by hand (npm run test:e2e).
describe('spellbook', () => {
  let api: NonNullable<SorcererTestApi['spellbook']>;
  before(async () => {
    api = (await vscode.extensions.getExtension('sorcererdev.sorcerer')!.activate() as SorcererTestApi).spellbook!;
  });

  it('Check puts the finding of a file not open in Problems', async () => {
    await vscode.commands.executeCommand('spellbook.check');
    const uri = vscode.Uri.file(PLANTED);
    const row = rowOfText(readFileSync(PLANTED, 'utf8'), 'import sqlite3');
    const found = await until('the finding from Check', () => {
      const marks = spellbookMarks(uri);
      return marks.length > 0 ? marks : undefined;
    });
    assert.deepEqual(found.map(d => [d.range.start.line, d.code, d.severity]), [[row, 'commands-use-ports', vscode.DiagnosticSeverity.Error]]);
  });

  it('the server marks an open file, and Check then lists its finding once', async () => {
    const uri = vscode.Uri.file(PLANTED);
    const doc = await vscode.workspace.openTextDocument(uri);
    await vscode.window.showTextDocument(doc);
    const row = rowOf(doc, 'import sqlite3');
    // opening the file takes it out of Check's list; the server's own finding comes instead
    await until('the server\'s finding on the import', () => {
      const found = spellbookMarks(uri).filter(d => d.range.start.line === row);
      return found.length === 1 ? found : undefined;
    }, 60_000);
    await vscode.commands.executeCommand('spellbook.check');
    const marks = spellbookMarks(uri).filter(d => d.code === 'commands-use-ports');
    assert.deepEqual(marks.map(d => d.range.start.line), [row], 'one finding, not two');
  });

  it('with_the_window_setting_off_the_quick_picks_run: New previews the plan as coloured documents, applies it, and marks the holes', async () => {
    await windowSetting(false);
    const said: [string, string][] = [];
    const asked: string[] = [];
    api.useAsker(answers(said, asked));
    const done = vscode.commands.executeCommand('spellbook.new');
    // the first new file is shown as a read-only preview, coloured as its language
    const preview = await until('the plan preview', () =>
      vscode.window.visibleTextEditors.find(e => e.document.uri.scheme === 'spellbook-plan'), 60_000)
      .catch(err => { throw new Error(`${String(err)}\nsaid: ${JSON.stringify(said)}`); });
    assert.match(preview.document.uri.path, /cancel_table\.py$/);
    assert.equal(preview.document.languageId, 'python');
    assert.match(preview.document.getText(), /class CancelTableInput:/);
    await applyPlan(done, said);
    assert.deepEqual(asked, ['command']);
    assert.deepEqual(said, []);
    assert.ok(existsSync(WRITTEN) && existsSync(join(COMMANDS, 'cancel_table__test.py')), 'both files are written');
    assert.ok(!previewOpen(), 'the preview tabs are closed');

    const uri = vscode.Uri.file(WRITTEN);
    const holes = await until('the hole marks', () => {
      const found = spellbookMarks(uri).filter(d => d.code === 'hole');
      return found.length === 3 ? found : undefined;
    }, 30_000);
    const lines = readFileSync(WRITTEN, 'utf8').split(/\r?\n/);
    const slices = holes.map(d => [d.range.start.line, lines[d.range.start.line].slice(d.range.start.character, d.range.end.character)]);
    assert.deepEqual(slices.slice(0, 2), [[9, 'todo_field'], [9, 'object']]);
    assert.equal(slices[2][0], 29);
    assert.match(String(slices[2][1]), /^raise NotImplementedError\("hole handle/);
  });

  it('after New the holes are snippet placeholders: type, Tab, and the status follows', async () => {
    const editor = vscode.window.activeTextEditor;
    assert.ok(editor, 'an editor is active');
    assert.equal(editor.document.uri.toString(), vscode.Uri.file(WRITTEN).toString());
    const disk = readFileSync(WRITTEN, 'utf8');
    // the snippet went in over the same text: nothing re-indented
    assert.equal(editor.document.getText().replace(/\r\n/g, '\n'), disk.replace(/\r\n/g, '\n'));
    assert.equal(editor.document.getText(editor.selection), 'todo_field');
    assert.equal(editor.selection.start.line, 9);
    assert.match(api.holeStatus() ?? '', /^hole 1 of 3 · field: its first input · type to replace · Tab next/);

    // VS Code's snippet keys act on the focused window; a test window without the keyboard (a
    // locked screen) moves the selection itself, which is all the session reads
    if (vscode.window.state.focused) {
      await vscode.commands.executeCommand('type', { text: 'id' });
      await vscode.commands.executeCommand('jumpToNextSnippetPlaceholder');
    } else {
      console.log('the window has no keyboard focus: the selection is moved by the test, not by Tab');
      await editor.edit(edit => edit.replace(editor.selection, 'id'), { undoStopBefore: false, undoStopAfter: false });
      editor.selection = new vscode.Selection(9, 8, 9, 14);
    }
    await until('the second hole selected', () => (editor.document.getText(editor.selection) === 'object' ? true : undefined), 5000)
      .catch(err => { throw new Error(`${String(err)}: line 9 ${JSON.stringify(editor.document.lineAt(9).text)}, selection ${JSON.stringify(editor.selection)}, status ${api.holeStatus()}`); });
    assert.match(editor.document.lineAt(9).text, /^ {4}id: object$/);
    await until('the status on hole 2', () => (api.holeStatus()?.startsWith('hole 2 of 3') ? true : undefined));
    assert.equal(readFileSync(WRITTEN, 'utf8'), disk, 'nothing is saved');

    await vscode.commands.executeCommand('leaveSnippet');
    editor.selection = new vscode.Selection(0, 0, 0, 0);
    await until('the session ended', () => (api.holeStatus() === undefined ? true : undefined));
  });

  it('Fix previews the change as a diff, applies it through the editor, and one undo takes it back', async () => {
    const said: [string, string][] = [];
    const asked: string[] = [];
    api.useAsker({
      pickChoice: async (input: { name: string }, items: string[]) => { asked.push(input.name); return items[0]; },
      say: (level: string, text: string) => { said.push([level, text]); },
    });
    const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(PLANTED));
    const editor = await vscode.window.showTextDocument(doc);
    const row = rowOf(doc, 'import sqlite3');
    editor.selection = new vscode.Selection(row, 0, row, 0);
    const before = doc.getText();
    const done = vscode.commands.executeCommand('spellbook.fixHere');
    // the changed file shows as VS Code's diff: its text on disk against the plan
    await until('the diff of the plan', () => vscode.window.tabGroups.all.flatMap(g => g.tabs)
      .find(t => t.input instanceof vscode.TabInputTextDiff && t.input.modified.scheme === 'spellbook-plan'), 60_000)
      .catch(err => { throw new Error(`${String(err)}\nsaid: ${JSON.stringify(said)}`); });
    await applyPlan(done, said);
    assert.deepEqual(said, []);
    assert.deepEqual(asked, ['port']);
    await until('the fix landed in the editor', () => (doc.getText().includes('import sqlite3') ? undefined : true), 30_000);
    assert.ok(doc.isDirty, 'the change is in the editor, unsaved');
    assert.equal(readFileSync(PLANTED, 'utf8').replace(/\r\n/g, '\n'), before.replace(/\r\n/g, '\n'), 'nothing is saved');
    // `undo` acts on the focused window; a test window without the keyboard (a locked screen)
    // ignores it, and the by-hand walk covers that step
    if (!vscode.window.state.focused) {
      console.log('the window has no keyboard focus: the undo step is left to the by-hand walk');
      return;
    }
    await vscode.window.showTextDocument(doc);
    await vscode.commands.executeCommand('undo');
    await until('the undo', () => (doc.getText() === before ? true : undefined), 5000);
  });

  it('the_window_generates_a_command_and_writes_its_files', async () => {
    await windowSetting(true);
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(vscode.Uri.file(PLANTED)));
    const done = vscode.commands.executeCommand('spellbook.new');
    await api.generate.settled();
    assert.ok(api.generate.viewModel()?.generators?.some(g => g.id === 'command'), 'the list holds the command generator');
    await api.generate.post({ pick: 'command' });
    await api.generate.settled();
    await api.generate.post({ edit: { input: 'command', text: 'refund_booking' } });
    await api.generate.settled();
    const view = api.generate.viewModel();
    assert.deepEqual(view?.form.find(input => input.name === 'command')?.value, 'refund_booking');
    assert.ok(planLines(view).some(line => line.startsWith('+ src/bistro/booking/commands/refund_booking.py (')), JSON.stringify(view?.plan));
    await api.generate.post({ apply: true });
    await done;
    assert.ok(existsSync(join(COMMANDS, 'refund_booking.py')) && existsSync(join(COMMANDS, 'refund_booking__test.py')), 'both files are written');
    await vscode.commands.executeCommand('leaveSnippet');
  });

  it('the_table_adds_a_row_ticks_a_flag_and_applies', async () => {
    await windowSetting(true);
    const done = vscode.commands.executeCommand('spellbook.new', { generator: 'table', inputs: { model: 'booking_note' } });
    await api.generate.settled();
    const rows = () => api.generate.viewModel()?.form.find(input => input.name === 'fields')?.rows;
    assert.deepEqual(rows()?.rows, [], 'the list starts with no row');
    // every edit goes to the server through the window: a row added, then its parts and flag
    const edits: PageEdit[] = [
      { input: 'fields', add_row: true },
      { input: 'fields', row: 0, part: 'name', text: 'title' },
      { input: 'fields', row: 0, part: 'kind', text: 'text' },
      { input: 'fields', row: 0, flag: 'unique', on: true },
    ];
    for (const edit of edits) {
      await api.generate.post({ edit });
      await api.generate.settled();
    }
    const row = rows()?.rows[0];
    assert.deepEqual(row?.cells.map(cell => [cell.part, cell.value, cell.applies]), [['name', 'title', true], ['kind', 'text', true], ['target', '', false]]);
    assert.deepEqual(row?.flags.map(flag => [flag.flag, flag.on]), [['unique', true], ['optional', false]]);
    assert.ok(planLines(api.generate.viewModel()).some(line => line.startsWith('+ src/bistro/booking_note.py (')), JSON.stringify(api.generate.viewModel()?.plan));
    await api.generate.post({ apply: true });
    await done;
    const written = readFileSync(join(ws, 'src', 'bistro', 'booking_note.py'), 'utf8');
    assert.match(written, /title: str\b.*# unique/, written);
    await vscode.commands.executeCommand('leaveSnippet');
  });

  it('the_window_comes_back_as_it_was_after_being_hidden', async () => {
    const done = vscode.commands.executeCommand('spellbook.new', { generator: 'command' });
    await api.generate.settled();
    await api.generate.post({ edit: { input: 'command', text: 'void_booking' } });
    await api.generate.post({ focus: 'command' });
    await api.generate.settled();
    const before = api.generate.viewModel();
    assert.ok(planLines(before).length > 0, 'the plan is drawn');
    assert.doesNotMatch(api.generate.html() ?? '', /void_booking/, 'the page given at the start had no value yet');
    // another editor in the panel's column hides the page (and its DOM)
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(vscode.Uri.file(PLANTED)), { viewColumn: vscode.ViewColumn.Active });
    await until('the panel hidden', () => (vscode.window.tabGroups.activeTabGroup.activeTab?.input instanceof vscode.TabInputWebview ? undefined : true));
    api.generate.reveal();
    await until('the panel shown', () => (vscode.window.tabGroups.activeTabGroup.activeTab?.input instanceof vscode.TabInputWebview ? true : undefined));
    await api.generate.settled();
    assert.deepEqual(api.generate.viewModel(), before);
    // the page itself is drawn anew from that state: before, the panel held only the page it
    // opened with (no value typed yet); the page it is given on coming back has the value, the
    // plan and the focus (what the page script puts on screen from it is covered in jsdom,
    // generateScript.test.ts)
    // the tab and the panel's view state reach the extension as two messages: the page is set
    // anew on the second, which may come after the tab is seen as active
    const page = await until('the page drawn anew', () => {
      const html = api.generate.html() ?? '';
      return html.includes('value="void_booking"') ? html : undefined;
    });
    assert.match(page, /data-input="command"[^>]* value="void_booking"/);
    assert.match(page, /<main id="generate" data-focus="command" data-focus-cell="">/);
    assert.match(page, /data-show-file="src\/bistro\/booking\/commands\/void_booking.py"/);
    await api.generate.post({ close: true });
    assert.equal(await done, undefined);
    assert.ok(!existsSync(join(COMMANDS, 'void_booking.py')), 'closing writes nothing');
  });

  it('new_with_a_generator_and_inputs_opens_the_window_with_the_inputs_given', async () => {
    // what a key binding's args give, and what a status step's form gives
    const done = vscode.commands.executeCommand('spellbook.new', { generator: 'command', inputs: { command: 'seat_party' } });
    await api.generate.settled();
    const view = api.generate.viewModel();
    assert.equal(view?.generators, undefined, 'the list is skipped');
    assert.equal(view?.form.find(input => input.name === 'command')?.value, 'seat_party');
    assert.ok(planLines(view).some(line => line.startsWith('+ src/bistro/booking/commands/seat_party.py (')), JSON.stringify(view?.plan));
    // Esc closes it, and nothing is written
    await api.generate.post({ close: true });
    assert.equal(await done, undefined);
    assert.ok(!existsSync(join(COMMANDS, 'seat_party.py')));
  });

  it('ctrl_s_applies_when_the_panel_is_active', async () => {
    const done = vscode.commands.executeCommand('spellbook.new', { generator: 'command', inputs: { command: 'seat_party' } });
    await api.generate.settled();
    // the command ctrl+s (cmd+s) runs while the panel is active (package.json binds it)
    await vscode.commands.executeCommand('sorcerer.generate.apply');
    await done;
    assert.ok(existsSync(join(COMMANDS, 'seat_party.py')), 'the plan was applied');
    await vscode.commands.executeCommand('leaveSnippet');
  });

  it('two_news_at_once_open_one_window', async () => {
    // a second Generate… while the first still asks for the generators (Enter twice in the
    // status view): the later one wins, and the first window is closed
    const first = vscode.commands.executeCommand('spellbook.new', { generator: 'command' });
    const second = vscode.commands.executeCommand('spellbook.new', { generator: 'command' });
    assert.equal(await first, undefined, 'the first window was closed by the second');
    await api.generate.settled();
    const windows = vscode.window.tabGroups.all.flatMap(group => group.tabs)
      .filter(tab => tab.input instanceof vscode.TabInputWebview && tab.input.viewType.includes('sorcerer.generate'));
    assert.equal(windows.length, 1);
    await api.generate.post({ close: true });
    await second;
  });

  it('esc_right_after_apply_still_finishes_the_apply', async () => {
    const done = vscode.commands.executeCommand('spellbook.new', { generator: 'command', inputs: { command: 'hold_table' } });
    await api.generate.settled();
    // the habit of save-then-close: Esc before the server has answered the apply
    await api.generate.post({ apply: true });
    await api.generate.post({ close: true });
    // New ends once the apply's reply has been followed up (before, it ended on the close, while
    // the server was still writing)
    await done;
    assert.ok(existsSync(join(COMMANDS, 'hold_table.py')), 'the plan was applied before New ended');
    await vscode.commands.executeCommand('leaveSnippet');
  });

  it('the owned region: a save and Spellbook: Sync write a closed file to disk; an open one gets an edit tied to its version', async () => {
    // the region set up as the corpus has it; its block is stale (cancel_table.py was written since)
    copyFileSync(process.env.SPELLBOOK_E2E_REGION_FILE!, EXPORTS);
    const saved = async (name: string) => {
      const path = join(COMMANDS, name);
      writeFileSync(path, '"""A command written by hand."""\n');
      const doc = await vscode.workspace.openTextDocument(vscode.Uri.file(path));
      const editor = await vscode.window.showTextDocument(doc);
      await editor.edit(edit => edit.insert(new vscode.Position(1, 0), '\n'));
      assert.ok(await doc.save(), `${name} is saved`);
    };
    await saved('seat_walk_in.py');
    await until('the region written to disk', () => {
      const text = readFileSync(EXPORTS, 'utf8');
      return text.includes('from .seat_walk_in import SeatWalkIn') ? text : undefined;
    }, 30_000);
    assert.match(readFileSync(EXPORTS, 'utf8'), /from \.cancel_table import CancelTable/);

    // Spellbook: Sync after a file is deleted outside the editor: the closed region file is
    // written to disk, not opened in a buffer
    const said: [string, string][] = [];
    api.useAsker({ say: (level: string, text: string) => { said.push([level, text]); } });
    rmSync(join(COMMANDS, 'seat_walk_in.py'));
    const syncing = vscode.commands.executeCommand('spellbook.sync');
    await until('the diff of the sync', () => (previewOpen() ? true : undefined), 60_000)
      .catch(err => { throw new Error(`${String(err)}\nsaid: ${JSON.stringify(said)}`); });
    await applyPlan(syncing, said);
    assert.deepEqual(said, []);
    assert.ok(!readFileSync(EXPORTS, 'utf8').includes('seat_walk_in'), 'the sync is on disk');
    assert.ok(!vscode.workspace.textDocuments.some(d => d.uri.fsPath === EXPORTS && d.isDirty), 'no buffer holds it');

    // open, with unsaved text of the person's own: the save's sync lands in the buffer, tied to
    // its version, and keeps that text
    const exports = await vscode.workspace.openTextDocument(vscode.Uri.file(EXPORTS));
    const shown = await vscode.window.showTextDocument(exports, { preview: false });
    await shown.edit(edit => edit.insert(new vscode.Position(0, 0), '# a note, not saved\n'));
    const onDisk = readFileSync(EXPORTS, 'utf8');
    await saved('seat_bar.py');
    await until('the sync landed in the open buffer', () => (exports.getText().includes('from .seat_bar import SeatBar') ? true : undefined), 30_000);
    assert.ok(exports.getText().startsWith('# a note, not saved'), 'the unsaved text is kept');
    assert.ok(exports.isDirty, 'the buffer is the person\'s to save');
    assert.equal(readFileSync(EXPORTS, 'utf8'), onDisk, 'the disk is not touched');
  });
});
