import * as assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import type { ViewModel } from '../../../src/spellbook/generateModel';
import { JSDOM, type PageElement } from 'jsdom';
import { formHtml, pageHtml } from '../../../src/spellbook/generatePage';
import { fixtureInputs, fixtureView } from './windowFixtures';

const VIEW: ViewModel = {
  filter: '',
  generator: { id: 'crud', name: 'CRUD' },
  form: [
    { name: 'model', label: 'Model', control: 'text', value: 'task', hints: [], edit: { input: 'model' } },
    { name: 'plural', label: 'Plural', control: 'text', value: 'tasks', hints: ['follows model'], edit: { input: 'plural' } },
    {
      name: 'feature', label: 'Feature', control: 'menu', value: 'projects', hints: ['new · will be created'], edit: { input: 'feature' },
      choices: [{ value: 'accounts', text: 'accounts', selected: false }, { value: 'projects', text: 'projects', selected: true }, { value: '', text: 'new…', selected: false, typeNew: true }],
    },
    { name: 'owner', label: 'Owner', control: 'text', value: '', hints: ['(empty)'], problem: 'Owner is missing', edit: { input: 'owner' } },
  ],
  plan: { files: [{ line: '+ src/task.rs (31 lines)', path: 'src/task.rs' }, { line: '~ src/app.rs (+3 −0)', path: 'src/app.rs' }], holes: '1 hole to fill', notes: [] },
  focus: 'plural',
  help: 'The table\'s name',
};

test('each_input_has_its_label_value_and_data_edit', () => {
  const html = formHtml(VIEW);
  assert.match(html, /<label for="input-0">Model<\/label>/);
  assert.match(html, /<input id="input-0" type="text" data-input="model" data-edit="\{&quot;input&quot;:&quot;model&quot;\}" value="task"/);
  assert.match(html, /<span class="hint">follows model<\/span>/);
  assert.match(html, /<select id="input-2" data-input="feature" data-edit="\{&quot;input&quot;:&quot;feature&quot;\}"/);
  assert.match(html, /<option value="projects" selected>projects<\/option>/);
  assert.match(html, /<option value="" data-type-new>new…<\/option>/);
});

test('the_problem_line_replaces_help_when_the_focused_input_has_one', () => {
  assert.match(formHtml(VIEW), /<p class="help" data-key="help">The table&#39;s name<\/p>/);
  const onOwner = formHtml({ ...VIEW, focus: 'owner', help: 'Problem: Owner is missing' });
  assert.match(onOwner, /<p class="help problem" data-key="help">Problem: Owner is missing<\/p>/);
  assert.match(onOwner, /data-input="owner"[^>]* class="has-problem"/);
});

test('the_page_has_a_csp_with_the_nonce_and_no_remote_source', () => {
  const html = pageHtml(VIEW, 'n0nce', 'vscode-webview://abc', 'vscode-webview://abc/media/generate.js', 'vscode-webview://abc/media/generate.css');
  const csp = /<meta http-equiv="Content-Security-Policy" content="([^"]*)">/.exec(html)?.[1];
  assert.equal(csp, "default-src 'none'; style-src vscode-webview://abc; script-src 'nonce-n0nce'; img-src vscode-webview://abc;");
  assert.match(html, /<script nonce="n0nce" src="vscode-webview:\/\/abc\/media\/generate.js"><\/script>/);
  assert.match(html, /<link rel="stylesheet" href="vscode-webview:\/\/abc\/media\/generate.css">/);
  assert.doesNotMatch(html, /https?:/, 'no remote resource');
  assert.doesNotMatch(html, /style="/, 'no inline style for the CSP to refuse');
  assert.match(html, /<main id="generate" data-focus="plural" data-focus-cell="">/);
});

test('values_are_html_escaped', () => {
  const evil: ViewModel = {
    ...VIEW,
    generator: { id: 'x', name: '<b>x</b>' },
    form: [{ name: 'a"b', label: '<script>alert(1)</script>', control: 'text', value: '"><script>alert(2)</script>', hints: ['<i>'], edit: { input: 'a"b' } }],
    plan: { stop: '<img src=x onerror=alert(3)>' },
    help: '<script>',
  };
  const html = formHtml(evil);
  assert.doesNotMatch(html, /<script|<img|<i>|<b>/);
  assert.match(html, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
  assert.match(html, /value="&quot;&gt;&lt;script&gt;alert\(2\)&lt;\/script&gt;"/);
  assert.match(html, /data-input="a&quot;b"/);
});

test('the_plan_lists_files_as_the_server_words_them', () => {
  const html = formHtml(VIEW);
  assert.match(html, /<button type="button" class="file" data-show-file="src\/task.rs">\+ src\/task.rs \(31 lines\)<\/button>/);
  assert.match(html, /<button type="button" class="file" data-show-file="src\/app.rs">~ src\/app.rs \(\+3 −0\)<\/button>/);
  assert.match(html, /<p class="holes">1 hole to fill<\/p>/);
  assert.match(html, /<button type="button" data-apply>Apply<\/button>/);
  assert.match(formHtml({ ...VIEW, plan: { stop: 'Owner is missing' } }), /<p class="problem" data-key="stop">Owner is missing<\/p>/);
});

test('a_plan_that_stopped_offers_to_make_it_again', () => {
  const html = formHtml({ ...VIEW, plan: { stop: 'that plan is gone (plans last ten minutes); make it again' } });
  assert.match(html, /<p class="problem" data-key="stop">that plan is gone \(plans last ten minutes\); make it again<\/p><button type="button" class="link" data-apply>Make the plan again<\/button>/);
});

test('a_form_that_stopped_shows_no_plan_being_made', () => {
  // no plan is asked of a form that stopped (a generator that does not load)
  const html = formHtml({ ...VIEW, plan: undefined, stop: 'no generator nope' });
  assert.doesNotMatch(html, /Making the plan/);
  assert.match(formHtml({ ...VIEW, plan: undefined }), /<p class="waiting">Making the plan…<\/p>/);
});

test('the_generator_list_has_the_filter_and_a_button_each', () => {
  const html = formHtml({ filter: 'cr', generators: [{ id: 'crud', name: 'CRUD', summary: 'A whole resource' }], form: [], help: '' });
  assert.match(html, /<input id="filter" type="text" data-filter value="cr"/);
  assert.match(html, /<button type="button" data-pick="crud"><span class="name">CRUD<\/span> <span class="summary">A whole resource<\/span><\/button>/);
  assert.doesNotMatch(html, /data-apply/);
});

// ---- rows, tick boxes and tables ----

const html = (name: string) => formHtml(fixtureView(name));
const dom = (name: string) => new JSDOM(`<main>${html(name)}</main>`).window.document;

test('rows_draw_a_column_per_part_and_a_checkbox_column_per_flag', () => {
  const doc = dom('spellbook_rows/plain');
  assert.deepEqual([...doc.querySelectorAll('thead th')].map(th => th.textContent), ['Name', 'Kind', 'Points to', 'Unique', 'Optional', '']);
  assert.equal(doc.querySelectorAll('tbody tr').length, 2, 'a row per item');
  const first = doc.querySelectorAll('tbody tr')[0];
  assert.equal((first.querySelector('input[type="text"]') as PageElement).value, 'title');
  const boxes = [...first.querySelectorAll('input[type="checkbox"]')] as PageElement[];
  assert.deepEqual(boxes.map(box => box.hasAttribute('checked')), [true, false], 'title is unique, not optional');
  assert.equal(boxes[0].dataset.edit, JSON.stringify({ input: 'fields', row: 0, flag: 'unique' }));
  assert.equal((first.querySelector('select') as PageElement).dataset.edit, JSON.stringify({ input: 'fields', row: 0, part: 'kind' }));
});

test('a_part_with_choices_is_a_select_and_one_with_suggest_has_a_datalist', () => {
  const kind = dom('spellbook_rows/plain').querySelector('tbody tr select') as PageElement;
  assert.deepEqual([...kind.options].map(option => [option.value, option.textContent, option.hasAttribute('selected')]), [
    ['bool', 'bool: yes or no', false], ['int', 'int: a whole number', false],
    ['ref', 'reference: points to a row in another table', false], ['text', 'text: words', true],
  ]);
  const suggesting = fixtureView('spellbook_rows/plain');
  const rows = suggesting.form.find(input => input.name === 'fields')!.rows!;
  rows.rows[0].cells[0].suggestions = ['unique', 'query:features'];
  const doc = new JSDOM(`<main>${formHtml(suggesting)}</main>`).window.document;
  const name = doc.querySelector('tbody tr input[type="text"]') as PageElement;
  assert.deepEqual([...doc.querySelectorAll(`datalist#${name.getAttribute('list')} option`)].map(option => option.getAttribute('value')), ['unique', 'query:features']);
});

test('a_cell_whose_applies_when_does_not_hold_is_empty_and_has_tabindex_minus_one', () => {
  const rows = [...dom('spellbook_rows/applies_when').querySelectorAll('tbody tr')];
  const cells = (row: PageElement) => [...row.querySelectorAll('td')];
  // owner is a ref: its target is shown, `unique` is not
  assert.ok(cells(rows[0])[2].querySelector('input'), 'the target of a ref');
  const noUnique = cells(rows[0])[3];
  assert.equal(noUnique.getAttribute('tabindex'), '-1');
  assert.equal(noUnique.children.length, 0);
  // title is text: no target, but unique
  const noTarget = cells(rows[1])[2];
  assert.equal(noTarget.getAttribute('tabindex'), '-1');
  assert.equal(noTarget.children.length, 0);
  assert.ok(cells(rows[1])[3].querySelector('input[type="checkbox"]'));
  // bool takes neither
  assert.equal(cells(rows[3])[3].getAttribute('tabindex'), '-1');
  assert.equal(rows[3].querySelectorAll('[tabindex="-1"]').length, 2);
});

test('a_row_with_a_problem_underlines_its_name', () => {
  const rows = [...dom('spellbook_rows/applies_when').querySelectorAll('tbody tr')];
  const name = rows[0].querySelector('input[type="text"]') as PageElement;
  assert.match(name.className, /has-problem/);
  assert.equal(name.title, '"accounts" does not exist yet: make it first with crud.');
  assert.doesNotMatch((rows[1].querySelector('input[type="text"]') as PageElement).className, /has-problem/);
});

test('add_and_remove_buttons_carry_their_edits', () => {
  const doc = dom('spellbook_rows/plain');
  const buttons = [...doc.querySelectorAll('button[data-edit]')] as PageElement[];
  assert.deepEqual(buttons.map(button => [button.textContent, JSON.parse(button.dataset.edit!)]), [
    ['Remove', { input: 'fields', remove_row: 0 }], ['Remove', { input: 'fields', remove_row: 1 }],
    ['Add a row', { input: 'fields', add_row: true }],
  ]);
});

test('a_made_item_is_checked_disabled_and_says_made', () => {
  const doc = dom('spellbook_picks/made');
  const boxes = [...doc.querySelectorAll('input[type="checkbox"]')] as PageElement[];
  assert.deepEqual(boxes.map(box => [box.hasAttribute('checked'), box.hasAttribute('disabled')]), [[false, false], [true, true]]);
  const made = boxes[1].closest('li')!;
  assert.match(made.textContent!, /log_set\(entry, reps, weight\)/);
  assert.match(made.querySelector('.state')!.textContent!, /^made$/);
  assert.equal(boxes[0].dataset.edit, JSON.stringify({ input: 'methods', pick: 0 }));
});

test('each_pick_shows_its_state_word', () => {
  const states = (name: string) => [...dom(name).querySelectorAll('li .state')].map(state => state.textContent);
  assert.deepEqual(states('spellbook_picks/new'), ['new', 'new']);
  assert.deepEqual(states('spellbook_picks/left_out'), ['left out', 'new']);
  assert.deepEqual(states('spellbook_picks/made'), ['left out', 'made']);
  const ticked = (name: string) => [...dom(name).querySelectorAll('input[type="checkbox"]')].map(box => box.hasAttribute('checked'));
  assert.deepEqual(ticked('spellbook_picks/new'), [true, true], 'offered and nobody said otherwise: ticked');
  assert.deepEqual(ticked('spellbook_picks/left_out'), [false, true], 'left out before: unticked');
});

test('each_table_and_column_name_is_a_text_box', () => {
  const doc = dom('spellbook_tables/plain');
  const boxes = [...doc.querySelectorAll('.tables input[type="text"]')] as PageElement[];
  const tables = fixtureInputs('spellbook_tables/plain').find(input => input.control === 'tables')!.tables!;
  assert.equal(boxes.length, tables.length + tables.reduce((count, table) => count + table.columns.length, 0), 'a box per table and per column');
  assert.deepEqual(boxes.slice(0, 2).map(box => [box.value, JSON.parse(box.dataset.edit!)]), [
    ['workouts', { input: 'tables', rename: { address: 'Workout' } }],
    ['id', { input: 'tables', rename: { address: 'Workout#id' } }],
  ]);
});

test('a_renamed_one_has_a_put_back_button', () => {
  const doc = dom('spellbook_tables/pick_table_rename');
  const back = [...doc.querySelectorAll('.tables button[data-edit]')] as PageElement[];
  assert.deepEqual(back.map(button => [button.textContent, JSON.parse(button.dataset.edit!)]), [['put back', { input: 'tables', put_back: 'Workout.entries.sets.weight#table' }]]);
  assert.equal(dom('spellbook_tables/plain').querySelectorAll('.tables button').length, 0, 'a name the rules gave has none');
});

test('each_judgement_is_a_select', () => {
  const doc = dom('spellbook_tables/pick_table_rename');
  const selects = [...doc.querySelectorAll('.tables select')] as PageElement[];
  assert.equal(selects.length, 1);
  assert.deepEqual(JSON.parse(selects[0].dataset.edit!), { input: 'tables', judge: { address: 'Workout.entries.sets.weight' } });
  assert.deepEqual([...selects[0].options].map(option => [option.value, option.textContent, option.hasAttribute('selected')]), [['inline', 'inline columns', false], ['table', 'own table', true]]);
});

test('each_seven_nvim_fixture_renders_without_throwing_and_shows_every_address', () => {
  const names = readdirSync(join(__dirname, '..', '..', '..', '..', 'test', 'fixtures', 'spellbook_tables')).filter(file => file.endsWith('.json'));
  assert.equal(names.length, 7);
  for (const file of names) {
    const name = `spellbook_tables/${file.replace(/\.json$/, '')}`;
    const rendered = html(name);
    const tables = fixtureInputs(name).find(input => input.control === 'tables')!.tables!;
    const addresses = tables.flatMap(table => [table.address, ...table.columns.map(column => column.address), ...table.judgements.map(judgement => judgement.address)]);
    for (const address of addresses) assert.ok(rendered.includes(`data-address="${address}"`), `${file} shows ${address}`);
  }
});

test('cell_text_is_escaped_in_the_three_controls', () => {
  const view = fixtureView('spellbook_rows/plain');
  const fields = view.form.find(input => input.name === 'fields')!;
  fields.rows!.rows[0].cells[0].value = '"><script>x</script>';
  fields.rows!.rows[0].cells[0].problem = '<b>';
  const evil = formHtml({ ...view, form: [fields, ...fixtureView('spellbook_picks/new').form, ...fixtureView('spellbook_tables/plain').form] });
  assert.doesNotMatch(evil, /<script|<b>/);
  const tables = fixtureView('spellbook_tables/plain');
  tables.form[1].tables!.tables[0].name = '"><img src=x>';
  tables.form[1].tables!.tables[0].note = '<i>';
  assert.doesNotMatch(formHtml(tables), /<img|<i>/);
});

test('a_locked_input_is_drawn_inert_and_each_list_has_its_own_suggestion_list', () => {
  const view = fixtureView('spellbook_rows/plain');
  const fields = view.form.find(input => input.name === 'fields')!;
  fields.rows!.rows[0].cells[0].suggestions = ['a'];
  const other = { ...fields, name: 'extras', rows: structuredClone(fields.rows!) };
  const doc = new JSDOM(`<main>${formHtml({ ...view, form: [fields, other] })}</main>`).window.document;
  const lists = [...doc.querySelectorAll('input[list]')].map(box => box.getAttribute('list'));
  assert.equal(new Set(lists).size, 2, 'one id for each list');
  assert.equal(doc.querySelectorAll('fieldset[disabled]').length, 0);
  const locked = new JSDOM(`<main>${formHtml({ ...view, form: [{ ...fields, locked: true }] })}</main>`).window.document;
  assert.equal(locked.querySelectorAll('fieldset[disabled]').length, 1);
  assert.ok(locked.querySelector('fieldset[disabled] table.rows'));
});

test('a_lockable_control_has_no_frame_of_its_own', () => {
  // the browser draws a fieldset with a grooved border, padding and margin; the lock must not
  // move the table or frame it
  const css = readFileSync(join(__dirname, '..', '..', '..', '..', 'media', 'generate.css'), 'utf8');
  const window = new JSDOM(`<style>${css}</style><main>${formHtml(fixtureView('spellbook_rows/plain'))}</main>`).window;
  const style = window.getComputedStyle(window.document.querySelector('fieldset.many')!);
  assert.deepEqual([style.borderTopWidth, style.marginTop, style.paddingTop, style.minWidth], ['0px', '0px', '0px', '0px']);
});
