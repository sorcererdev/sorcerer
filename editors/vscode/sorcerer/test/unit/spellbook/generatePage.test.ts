import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import type { ViewModel } from '../../../src/spellbook/generateModel';
import { formHtml, pageHtml } from '../../../src/spellbook/generatePage';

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
  assert.match(html, /<main id="generate" data-focus="plural">/);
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

test('the_generator_list_has_the_filter_and_a_button_each', () => {
  const html = formHtml({ filter: 'cr', generators: [{ id: 'crud', name: 'CRUD', summary: 'A whole resource' }], form: [], help: '' });
  assert.match(html, /<input id="filter" type="text" data-filter value="cr"/);
  assert.match(html, /<button type="button" data-pick="crud"><span class="name">CRUD<\/span> <span class="summary">A whole resource<\/span><\/button>/);
  assert.doesNotMatch(html, /data-apply/);
});
