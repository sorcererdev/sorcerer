import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { JSDOM, type PageElement, type PageWindow } from 'jsdom';
import type { ViewModel } from '../../../src/spellbook/generateModel';
import { formHtml, pageHtml } from '../../../src/spellbook/generatePage';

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

test('a_form_message_swaps_the_form_and_restores_focus_and_caret', () => {
  const { window } = page();
  const plural = field(window, 'plural');
  plural.focus();
  // the person has typed `taskses` and the caret sits after `task`; the reply of an earlier
  // keystroke comes back with `tasks`
  plural.value = 'taskses';
  plural.setSelectionRange(4, 4);
  const reply = { ...VIEW, form: VIEW.form.map(input => (input.name === 'model' ? { ...input, value: 'tag' } : input)) };
  window.dispatchEvent(new window.MessageEvent('message', { data: { form: formHtml(reply), focus: 'plural' } }));
  const swapped = field(window, 'plural');
  assert.notEqual(swapped, plural, 'the form was swapped');
  assert.equal(field(window, 'model').value, 'tag');
  assert.equal(window.document.activeElement, swapped);
  assert.equal(swapped.value, 'taskses', 'what the person is typing is kept');
  assert.deepEqual([swapped.selectionStart, swapped.selectionEnd], [4, 4]);
});

test('escape_posts_close', () => {
  const { window, posted } = page();
  field(window, 'model').dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  assert.deepEqual(posted.at(-1), { close: true });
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
