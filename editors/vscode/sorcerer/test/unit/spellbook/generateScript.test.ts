import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { JSDOM, type PageElement, type PageWindow } from 'jsdom';
import { afterReply, callFor, type GenerateState, pageEventOf, startState, viewModel, type ViewModel } from '../../../src/spellbook/generateModel';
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
