import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { JSDOM, type PageElement, type PageWindow } from 'jsdom';
import { afterReply, callFor, type FormInput, type GenerateState, pageEventOf, startState, viewModel, type ViewModel } from '../../../src/spellbook/generateModel';
import type { FormItem } from '../../../src/spellbook/generateControls';
import { formHtml, pageHtml } from '../../../src/spellbook/generatePage';
import { fixtureInputs, fixtureView, viewOfInputs } from './windowFixtures';

// the tests run from out/test/unit/spellbook: the script is in the extension's media folder
const SCRIPT = readFileSync(join(__dirname, '..', '..', '..', '..', 'media', 'generate.js'), 'utf8');

const VIEW: ViewModel = {
  filter: '',
  generator: { id: 'crud', name: 'CRUD' },
  form: [
    { name: 'model', label: 'Model', control: 'text', value: 'task', hints: [], edit: { input: 'model' } },
    { name: 'plural', label: 'Plural', control: 'text', value: 'tasks', hints: ['follows model'], edit: { input: 'plural' } },
    {
      name: 'feature', label: 'Feature', control: 'menu', value: 'projects', hints: [], edit: { input: 'feature' },
      choices: [{ value: 'accounts', text: 'accounts', selected: false }, { value: 'projects', text: 'projects', selected: true }, { value: '', text: 'new…', selected: false, typeNew: true }],
    },
  ],
  plan: { files: [{ line: '+ src/task.rs (31 lines)', path: 'src/task.rs' }], holes: '1 hole to fill', notes: [] },
  focus: 'model',
  help: '',
};

// page loads the page in a DOM stand-in with the script run in it; `posted` is what the script
// sent to the extension (as the extension gets it: plain JSON).
function page(view: ViewModel = VIEW): { window: PageWindow; posted: unknown[] } {
  const dom = new JSDOM(pageHtml(view, 'n', 'self', 'generate.js', 'generate.css'), { runScripts: 'outside-only' });
  const posted: unknown[] = [];
  (dom.window as unknown as { acquireVsCodeApi: () => unknown }).acquireVsCodeApi = () => ({ postMessage: (message: unknown) => posted.push(JSON.parse(JSON.stringify(message))) });
  dom.window.eval(SCRIPT);
  return { window: dom.window, posted };
}

function field(window: PageWindow, name: string): PageElement {
  const found = [...window.document.querySelectorAll('[data-input]')].find(el => el.dataset.input === name);
  assert.ok(found, `the field ${name}`);
  return found;
}

test('the_page_puts_the_focus_where_the_view_model_says', () => {
  const { window } = page();
  assert.equal(window.document.activeElement, field(window, 'model'));
});

test('typing_in_a_text_box_posts_its_edit', () => {
  const { window, posted } = page();
  const model = field(window, 'model');
  model.value = 'project';
  model.dispatchEvent(new window.Event('input', { bubbles: true }));
  assert.deepEqual(posted.at(-1), { edit: { input: 'model', text: 'project' } });
});

test('a_select_change_posts_its_edit', () => {
  const { window, posted } = page();
  const feature = field(window, 'feature');
  feature.selectedIndex = 0;
  feature.dispatchEvent(new window.Event('change', { bubbles: true }));
  assert.deepEqual(posted.at(-1), { edit: { input: 'feature', text: 'accounts' } });
  // `new…` asks for a text box, and sends no value
  feature.selectedIndex = 2;
  feature.dispatchEvent(new window.Event('change', { bubbles: true }));
  assert.deepEqual(posted.at(-1), { typeNew: 'feature' });
});

test('focus_posts_focus', () => {
  const { window, posted } = page();
  field(window, 'plural').focus();
  assert.deepEqual(posted.at(-1), { focus: 'plural' });
});

test('a_form_message_keeps_the_field_being_typed_in_with_its_text_and_caret', () => {
  const { window } = page();
  const plural = field(window, 'plural');
  plural.focus();
  // the person has typed `taskses` and the caret sits after `task`; the reply of an earlier
  // keystroke comes back with `tasks`, and model's value changed
  plural.value = 'taskses';
  plural.setSelectionRange(4, 4);
  const reply = { ...VIEW, form: VIEW.form.map(input => (input.name === 'model' ? { ...input, value: 'tag' } : input)) };
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(reply), focus: 'plural' } }));
  assert.equal(field(window, 'plural'), plural, 'the field being typed in is the same element');
  assert.equal(field(window, 'model').value, 'tag');
  assert.equal(window.document.activeElement, plural);
  assert.equal(plural.value, 'taskses', 'what the person is typing is kept');
  assert.deepEqual([plural.selectionStart, plural.selectionEnd], [4, 4]);
});

test('a_draw_caused_by_its_own_edit_keeps_the_text_box_and_a_select_the_same_element', () => {
  const { window } = page();
  const model = field(window, 'model');
  model.focus();
  model.value = 'project';
  model.dispatchEvent(new window.Event('input', { bubbles: true }));
  // the reply: the value, a new hint after plural, the help line
  const after = { ...VIEW, form: VIEW.form.map(input => (input.name === 'model' ? { ...input, value: 'project' } : input.name === 'plural' ? { ...input, value: 'projects' } : input)), help: 'The model' };
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(after), focus: 'model' } }));
  assert.equal(field(window, 'model'), model);
  assert.equal(window.document.activeElement, model);
  assert.equal(field(window, 'plural').value, 'projects');
  // a menu being opened is not replaced by the draw its focus causes
  const feature = field(window, 'feature');
  feature.focus();
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml({ ...after, focus: 'feature', help: 'The feature' }), focus: 'feature' } }));
  assert.equal(field(window, 'feature'), feature);
  assert.equal(window.document.activeElement, feature);
});

// typedIn focuses the field, types `text` into it and puts the caret at `caret`.
function typedIn(window: PageWindow, name: string, text: string, caret: number): PageElement {
  const typed = field(window, name);
  typed.focus();
  typed.value = text;
  typed.setSelectionRange(caret, caret);
  return typed;
}

function drawn(window: PageWindow, view: ViewModel): void {
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(view), focus: view.focus } }));
}

test('a_stop_line_coming_and_going_above_the_focused_field_leaves_it_as_typed', () => {
  const { window } = page();
  const plural = typedIn(window, 'plural', 'taskses', 3);
  drawn(window, { ...VIEW, stop: 'Open the form again: it was made by another spellbook.', focus: 'plural' });
  assert.ok(window.document.querySelector('[data-key="stop"]'), 'the stop line is drawn');
  assert.equal(field(window, 'plural'), plural);
  assert.equal(window.document.activeElement, plural);
  assert.equal(plural.value, 'taskses');
  assert.deepEqual([plural.selectionStart, plural.selectionEnd], [3, 3]);
  drawn(window, { ...VIEW, focus: 'plural' });
  assert.equal(window.document.querySelector('[data-key="stop"]'), null, 'the stop line is gone');
  assert.equal(field(window, 'plural'), plural);
  assert.equal(window.document.activeElement, plural);
  assert.equal(plural.value, 'taskses');
  assert.deepEqual([plural.selectionStart, plural.selectionEnd], [3, 3]);
});

test('an_input_drawn_before_the_focused_one_leaves_it_as_typed', () => {
  const { window } = page();
  const plural = typedIn(window, 'plural', 'taskses', 5);
  const app = { name: 'app', label: 'App', control: 'text' as const, value: 'bistro', hints: [], edit: { input: 'app' } };
  drawn(window, { ...VIEW, form: [app, ...VIEW.form], focus: 'plural' });
  assert.deepEqual([...window.document.querySelectorAll('[data-input]')].map(each => each.dataset.input), ['app', 'model', 'plural', 'feature']);
  assert.equal(field(window, 'app').value, 'bistro');
  assert.equal(field(window, 'plural'), plural);
  assert.equal(window.document.activeElement, plural);
  assert.equal(plural.value, 'taskses');
  assert.deepEqual([plural.selectionStart, plural.selectionEnd], [5, 5]);
});

test('a_menu_whose_choices_change_posts_the_new_value_when_picked', () => {
  const { window, posted } = page();
  const billing = { ...VIEW, form: VIEW.form.map(input => (input.name === 'feature'
    ? { ...input, choices: [{ value: 'billing', text: 'billing · Billing', selected: false }, { value: 'projects', text: 'projects', selected: true }] }
    : input)) };
  drawn(window, billing);
  const feature = field(window, 'feature');
  feature.selectedIndex = 0;
  feature.dispatchEvent(new window.Event('change', { bubbles: true }));
  assert.deepEqual(posted.at(-1), { edit: { input: 'feature', text: 'billing' } });
});

test('a_menu_turned_text_box_gets_the_focus_without_telling_it', () => {
  const { window, posted } = page();
  field(window, 'feature').focus();
  const count = posted.length;
  const typing = { ...VIEW, form: VIEW.form.map(input => (input.name === 'feature' ? { ...input, control: 'text' as const, value: '', choices: undefined } : input)), focus: 'feature' };
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(typing), focus: 'feature' } }));
  assert.equal(window.document.activeElement, field(window, 'feature'));
  assert.equal(posted.length, count, 'a focus the script gives is not a person\'s');
});

test('the_page_and_a_host_that_draws_on_every_message_settle', async () => {
  // a stand-in host: the real model and page; it draws after every message the page posts,
  // even when nothing changed, which is the worst a host can do
  const { window, posted } = page();
  const empty = { name: 'model', label: 'Model', help: 'The model', control: 'text', value: '', default_uses: [], optional: false, problem: null };
  const opened = callFor(startState([{ id: 'crud', name: 'CRUD', summary: '' }], []), { pick: 'crud' }, null).state;
  let state: GenerateState = afterReply(opened, opened.generation, { given: {}, inputs: [empty, { ...empty, name: 'plural', label: 'Plural' }], plan_inputs: {} });
  let draws = 0;
  let answered = 0;
  const answer = async () => {
    while (answered < posted.length && draws < 100) {
      const event = pageEventOf(posted[answered++]);
      if (event) state = callFor(state, event, null).state;
      const view = viewModel(state);
      draws += 1;
      await new Promise(resolve => setTimeout(resolve, 0));
      window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(view), focus: view.focus } }));
    }
  };
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(viewModel(state)), focus: undefined } }));
  field(window, 'model').focus();
  field(window, 'plural').focus();
  await answer();
  await new Promise(resolve => setTimeout(resolve, 20));
  await answer();
  // the page loads with the focus on model (where the extension holds it); the person's one
  // move, to plural, is the only message
  assert.deepEqual(posted, [{ focus: 'plural' }]);
  assert.ok(draws < 10, `${draws} draws`);
});

test('escape_posts_close', () => {
  const { window, posted } = page();
  field(window, 'model').dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  assert.deepEqual(posted.at(-1), { close: true });
});

test('escape_during_a_composition_does_not_close', () => {
  // an input method (Japanese, Chinese) takes Esc to cancel what is being composed
  const { window, posted } = page();
  const count = posted.length;
  field(window, 'model').dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, isComposing: true }));
  assert.equal(posted.length, count);
});

test('clicking_a_plan_file_posts_show_file', () => {
  const { window, posted } = page();
  window.document.querySelector('[data-show-file]')!.click();
  assert.deepEqual(posted.at(-1), { showFile: 'src/task.rs' });
  window.document.querySelector('[data-apply]')!.click();
  assert.deepEqual(posted.at(-1), { apply: true });
});

test('the_filter_posts_what_is_typed_and_enter_picks_the_first_generator', () => {
  const { window, posted } = page({ filter: '', generators: [{ id: 'crud', name: 'CRUD', summary: 'A resource' }, { id: 'query', name: 'Query', summary: 'A query' }], form: [], help: '' });
  const filter = window.document.querySelector('[data-filter]')!;
  assert.equal(window.document.activeElement, filter);
  filter.value = 'cr';
  filter.dispatchEvent(new window.Event('input', { bubbles: true }));
  assert.deepEqual(posted.at(-1), { filter: 'cr' });
  filter.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  assert.deepEqual(posted.at(-1), { pick: 'crud' });
});

// ---- rows, tick boxes and tables ----

function boxOf(window: PageWindow, edit: unknown): PageElement {
  const found = [...window.document.querySelectorAll('[data-edit]')].find(el => el.dataset.edit === JSON.stringify(edit));
  assert.ok(found, `the control of ${JSON.stringify(edit)}`);
  return found;
}

test('a_checkbox_posts_its_edit_with_on', () => {
  const { window, posted } = page(fixtureView('spellbook_rows/plain'));
  const unique = boxOf(window, { input: 'fields', row: 0, flag: 'unique' });
  unique.checked = false;
  unique.dispatchEvent(new window.Event('change', { bubbles: true }));
  assert.deepEqual(posted.at(-1), { edit: { input: 'fields', row: 0, flag: 'unique', on: false } });
  const optional = boxOf(window, { input: 'fields', row: 0, flag: 'optional' });
  optional.checked = true;
  optional.dispatchEvent(new window.Event('change', { bubbles: true }));
  assert.deepEqual(posted.at(-1), { edit: { input: 'fields', row: 0, flag: 'optional', on: true } });
  assert.equal(posted.filter(message => JSON.stringify(message).includes('"text"')).length, 0, 'a box is sent with on and never with text');
  // ticking a tick box of picks
  const picks = page(fixtureView('spellbook_picks/new'));
  const first = boxOf(picks.window, { input: 'methods', pick: 0 });
  first.checked = false;
  first.dispatchEvent(new picks.window.Event('change', { bubbles: true }));
  assert.deepEqual(picks.posted.at(-1), { edit: { input: 'methods', pick: 0, on: false } });
});

test('a_cell_a_name_and_a_judgement_post_their_edits_with_text', () => {
  const rows = page(fixtureView('spellbook_rows/plain'));
  const cell = boxOf(rows.window, { input: 'fields', row: 0, part: 'name' });
  cell.value = 'heading';
  cell.dispatchEvent(new rows.window.Event('input', { bubbles: true }));
  assert.deepEqual(rows.posted.at(-1), { edit: { input: 'fields', row: 0, part: 'name', text: 'heading' } });
  const kind = boxOf(rows.window, { input: 'fields', row: 0, part: 'kind' });
  kind.selectedIndex = 1;
  kind.dispatchEvent(new rows.window.Event('change', { bubbles: true }));
  assert.deepEqual(rows.posted.at(-1), { edit: { input: 'fields', row: 0, part: 'kind', text: 'int' } });
  const tables = page(fixtureView('spellbook_tables/pick_table_rename'));
  const name = boxOf(tables.window, { input: 'tables', rename: { address: 'Workout' } });
  name.value = 'sessions';
  name.dispatchEvent(new tables.window.Event('input', { bubbles: true }));
  assert.deepEqual(tables.posted.at(-1), { edit: { input: 'tables', rename: { address: 'Workout' }, text: 'sessions' } });
  const judgement = boxOf(tables.window, { input: 'tables', judge: { address: 'Workout.entries.sets.weight' } });
  judgement.selectedIndex = 0;
  judgement.dispatchEvent(new tables.window.Event('change', { bubbles: true }));
  assert.deepEqual(tables.posted.at(-1), { edit: { input: 'tables', judge: { address: 'Workout.entries.sets.weight' }, text: 'inline' } });
});

test('add_remove_and_put_back_buttons_post_their_edit_as_it_is', () => {
  const rows = page(fixtureView('spellbook_rows/plain'));
  boxOf(rows.window, { input: 'fields', add_row: true }).click();
  assert.deepEqual(rows.posted.at(-1), { edit: { input: 'fields', add_row: true } });
  boxOf(rows.window, { input: 'fields', remove_row: 1 }).click();
  assert.deepEqual(rows.posted.at(-1), { edit: { input: 'fields', remove_row: 1 } });
  const tables = page(fixtureView('spellbook_tables/pick_table_rename'));
  boxOf(tables.window, { input: 'tables', put_back: 'Workout.entries.sets.weight#table' }).click();
  assert.deepEqual(tables.posted.at(-1), { edit: { input: 'tables', put_back: 'Workout.entries.sets.weight#table' } });
});

test('a_draw_with_a_row_added_keeps_the_cell_being_typed_in_and_updates_the_boxes', () => {
  const { window } = page(fixtureView('spellbook_rows/plain'));
  const cell = boxOf(window, { input: 'fields', row: 0, part: 'name' });
  cell.focus();
  cell.value = 'headingx';
  const unique = boxOf(window, { input: 'fields', row: 0, flag: 'unique' });
  assert.equal(unique.checked, true);
  // the reply: the same form with one more row, and `unique` of the first row cleared
  const view = fixtureView('spellbook_rows/plain');
  const fields = view.form.find(input => input.name === 'fields')!.rows!;
  fields.rows = [...fields.rows, { ...fields.rows[1], cells: fields.rows[1].cells.map(each => ({ ...each, value: '' })) }];
  fields.rows[0].flags[0].on = false;
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(view), focus: 'fields' } }));
  assert.equal(boxOf(window, { input: 'fields', row: 0, part: 'name' }), cell, 'the cell in use is the same element');
  assert.equal(cell.value, 'headingx');
  assert.equal(window.document.querySelectorAll('tbody tr').length, 3);
  assert.equal(boxOf(window, { input: 'fields', row: 0, flag: 'unique' }).checked, false, 'a box takes the server\'s state');
});

test('the_page_puts_the_focus_on_the_cell_the_view_model_names_and_tells_a_cell_focus', () => {
  const view = fixtureView('spellbook_rows/plain');
  const { window, posted } = page({ ...view, focus: 'fields', focusCell: 'box:1:name' });
  assert.equal(window.document.activeElement, boxOf(window, { input: 'fields', row: 1, part: 'name' }));
  const first = boxOf(window, { input: 'fields', row: 0, part: 'name' });
  first.focus();
  assert.deepEqual(posted.slice(-2), [{ focus: 'fields' }, { cell: 'box:0:name' }]);
});

test('a_focused_cell_drawn_disabled_shows_what_the_server_has_not_what_was_typed', () => {
  const { window } = page(fixtureView('spellbook_rows/plain'));
  const cell = boxOf(window, { input: 'fields', row: 1, part: 'name' });
  cell.focus();
  const before = cell.value;
  cell.value = 'typed while a remove was out';
  // the draw that locks the table (the browser may leave the box as the active element)
  const view = fixtureView('spellbook_rows/plain');
  view.form = view.form.map(input => (input.name === 'fields' ? { ...input, locked: true } : input));
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(view), focus: 'fields', cell: 'box:1:name' } }));
  assert.equal(boxOf(window, { input: 'fields', row: 1, part: 'name' }).value, before, 'the refused typing is not kept');
});

// ---- menus whose options move under the person ----

const FEATURE: FormInput = {
  name: 'feature', label: 'Feature', help: '', control: 'menu', value: '', default_uses: [], optional: false, problem: null,
  choices: [{ value: 'accounts', label: '' }, { value: 'billing', label: '' }, { value: 'projects', label: '' }],
};

// featureView is the window with one menu, Feature, holding `value`.
function featureView(value: string, changed: Partial<FormInput> = {}): ViewModel {
  return viewOfInputs([{ ...FEATURE, ...changed, value }]);
}

// picked focuses the menu, picks `value` in it as a person does and answers the menu.
function picked(window: PageWindow, menu: PageElement, value: string): PageElement {
  menu.focus();
  menu.value = value;
  menu.dispatchEvent(new window.Event('change', { bubbles: true }));
  return menu;
}

// shown is what a menu shows: the text of its selected option.
function shown(menu: PageElement): string | undefined {
  return menu.options[menu.selectedIndex]?.textContent ?? undefined;
}

test('picking_in_a_menu_that_must_be_filled_keeps_what_was_picked_when_choose_goes', () => {
  const { window } = page(featureView(''));
  const feature = picked(window, field(window, 'feature'), 'accounts');
  // the reply lists the choices without `choose…`: each option moves up one place
  drawn(window, { ...featureView('accounts'), focus: 'feature' });
  assert.equal(field(window, 'feature'), feature, 'the menu in use is the same element');
  assert.equal(feature.value, 'accounts');
  assert.equal(shown(feature), 'accounts');
});

test('picking_the_last_option_of_a_menu_that_must_be_filled_keeps_it', () => {
  const { window } = page(featureView(''));
  const feature = picked(window, field(window, 'feature'), 'projects');
  drawn(window, { ...featureView('projects'), focus: 'feature' });
  assert.equal(feature.value, 'projects');
  assert.equal(shown(feature), 'projects');
});

test('picking_the_kind_of_a_new_row_keeps_what_was_picked', () => {
  const inputs = fixtureInputs('spellbook_rows/plain');
  const withKind = (kind: string): ViewModel => viewOfInputs(inputs.map(input => (input.name === 'fields'
    ? { ...input, items: (input.items as FormItem[]).map((item, row) => (row === 0 ? { ...item, parts: { ...item.parts, kind } } : item)) }
    : input)));
  const { window } = page(withKind(''));
  const kind = picked(window, boxOf(window, { input: 'fields', row: 0, part: 'kind' }), 'int');
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(withKind('int')), focus: 'fields', cell: 'box:0:kind' } }));
  assert.equal(boxOf(window, { input: 'fields', row: 0, part: 'kind' }), kind, 'the cell in use is the same element');
  assert.equal(kind.value, 'int');
  assert.equal(shown(kind), 'int: a whole number');
});

test('a_menu_not_in_use_shows_the_servers_value', () => {
  const { window } = page({ ...featureView('accounts'), focus: undefined });
  field(window, 'feature').blur();
  drawn(window, { ...featureView('billing'), focus: undefined });
  assert.equal(field(window, 'feature').value, 'billing');
  // and a menu not in use whose options move takes the server's value, not its old place
  drawn(window, { ...featureView('billing', { optional: true }), focus: undefined });
  assert.equal(field(window, 'feature').value, 'billing');
  assert.equal(shown(field(window, 'feature')), 'billing');
});

test('a_menu_in_use_whose_held_value_is_gone_shows_the_servers', () => {
  const { window } = page(featureView('accounts'));
  const feature = picked(window, field(window, 'feature'), 'billing');
  // the server no longer offers billing, and holds accounts
  drawn(window, { ...featureView('accounts', { choices: [{ value: 'accounts', label: '' }, { value: 'projects', label: '' }] }), focus: 'feature' });
  assert.equal(feature.value, 'accounts');
  assert.equal(shown(feature), 'accounts');
});

test('a_menu_in_use_keeps_what_it_holds_when_its_choices_change', () => {
  const { window } = page(featureView('accounts'));
  const feature = picked(window, field(window, 'feature'), 'projects');
  // a draw that answers an earlier edit: a new choice comes before the one held
  drawn(window, { ...featureView('accounts', { choices: [{ value: 'accounts', label: '' }, { value: 'archive', label: '' }, { value: 'billing', label: '' }, { value: 'projects', label: '' }] }), focus: 'feature' });
  assert.equal(feature.value, 'projects');
  assert.equal(shown(feature), 'projects');
});

test('new_stays_picked_while_the_menu_is_in_use', () => {
  const view = featureView('accounts', { allow_new: true, optional: true });
  const { window } = page(view);
  const feature = field(window, 'feature');
  feature.focus();
  feature.selectedIndex = feature.options.length - 1;
  feature.dispatchEvent(new window.Event('change', { bubbles: true }));
  drawn(window, { ...view, help: 'Type the new name', focus: 'feature' });
  assert.equal(shown(feature), 'new…');
});
