// The generator window's HTML, from its view model (no editor code, so node's test runner covers
// it). Every text is escaped; the page runs one script, media/generate.js, by its nonce, and
// loads nothing from outside the extension's media folder.
//
// The script reads these attributes, and needs nothing else to wire a control:
// - `data-edit` on every control that edits the form: the JSON of its edit without the value
//   (`{"input":"model"}`); the script posts it with `text` filled from the control;
// - `data-input` on every text box and menu: the input it shows, for the focus;
// - `data-key` on the parts whose place can change (an input's row, the stop and help lines, a
//   planned file, a generator): the script matches a part to the one on screen by it, so a line
//   that comes or goes above the focused field never replaces that field;
// - `data-pick`, `data-show-file`, `data-apply`, `data-change`, `data-filter`, `data-type-new`
//   on the buttons, the filter box and a menu's `new…`.
import type { ChoiceView, InputView, PlanView, ViewModel } from './generateModel';

// pageHtml is the whole page: its content security policy (only the stylesheet and script of
// the media folder, the script by its nonce), then the form in `<main>`, with the input to
// focus once the page has loaded.
export function pageHtml(view: ViewModel, nonce: string, cspSource: string, scriptUri: string, styleUri: string): string {
  const csp = `default-src 'none'; style-src ${cspSource}; script-src 'nonce-${nonce}'; img-src ${cspSource};`;
  return [
    '<!DOCTYPE html>',
    '<html lang="en">',
    '<head>',
    '<meta charset="UTF-8">',
    `<meta http-equiv="Content-Security-Policy" content="${csp}">`,
    '<meta name="viewport" content="width=device-width, initial-scale=1.0">',
    `<link rel="stylesheet" href="${escaped(styleUri)}">`,
    '<title>Generate</title>',
    '</head>',
    '<body>',
    `<main id="generate" data-focus="${escaped(view.focus ?? '')}">${formHtml(view)}</main>`,
    `<script nonce="${escaped(nonce)}" src="${escaped(scriptUri)}"></script>`,
    '</body>',
    '</html>',
  ].join('\n');
}

// formHtml is what `<main>` holds: the generator list while none is picked, else the form and
// the plan side by side. The panel posts it after each change and the script swaps it in.
export function formHtml(view: ViewModel): string {
  if (view.generators) return generatorsHtml(view.filter, view.generators);
  return `<div class="window"><section class="form">${formPartHtml(view)}</section><section class="plan">${planHtml(view.plan)}</section></div>`;
}

function generatorsHtml(filter: string, generators: NonNullable<ViewModel['generators']>): string {
  const rows = generators.map(each =>
    `<li data-key="generator:${escaped(each.id)}"><button type="button" data-pick="${escaped(each.id)}"><span class="name">${escaped(each.name)}</span> <span class="summary">${escaped(each.summary)}</span></button></li>`);
  const none = generators.length === 0 ? ['<li class="none">No generator matches.</li>'] : [];
  return `<section class="generators"><input id="filter" type="text" data-filter value="${escaped(filter)}" placeholder="Type to narrow the generators" aria-label="Generators">`
    + `<ul>${[...rows, ...none].join('')}</ul></section>`;
}

// formPartHtml is the form's heading with its `change` link, the form's stop when it stopped,
// one row per input, and the help line.
function formPartHtml(view: ViewModel): string {
  const heading = `<header><h1>${escaped(view.generator?.name ?? '')}</h1> <button type="button" class="link" data-change>change</button></header>`;
  const stop = view.stop ? `<p class="problem" data-key="stop">${escaped(view.stop)}</p>` : '';
  const rows = view.form.map((input, index) => inputHtml(input, `input-${index}`)).join('');
  const help = `<p class="help${view.help.startsWith('Problem: ') ? ' problem' : ''}" data-key="help">${escaped(view.help)}</p>`;
  return `${heading}${stop}<div class="inputs">${rows}</div>${help}`;
}

// inputHtml is one input: its label, its control, the grey words after it, and what was read of
// a root, dimmed under it.
function inputHtml(input: InputView, id: string): string {
  const hints = input.hints.map(hint => `<span class="hint">${escaped(hint)}</span>`).join(' ');
  const read = input.read ? `<div class="read">${input.read.map(line => `<div>${escaped(line)}</div>`).join('')}</div>` : '';
  return `<div class="input" data-key="row:${escaped(input.name)}"><label for="${id}">${escaped(input.label)}</label>`
    + `<div class="control">${controlHtml(input, id)} ${hints}${read}</div></div>`;
}

function controlHtml(input: InputView, id: string): string {
  const shared = `id="${id}" data-input="${escaped(input.name)}" data-edit="${escaped(JSON.stringify(input.edit))}"${input.problem ? ' class="has-problem"' : ''}`;
  if (input.control === 'menu') return `<select ${shared}>${(input.choices ?? []).map(optionHtml).join('')}</select>`;
  return `<input id="${id}" type="text" data-input="${escaped(input.name)}" data-edit="${escaped(JSON.stringify(input.edit))}" value="${escaped(input.value)}"${input.problem ? ' class="has-problem"' : ''}>`;
}

function optionHtml(choice: ChoiceView): string {
  if (choice.typeNew) return `<option value="" data-type-new>${escaped(choice.text)}</option>`;
  return `<option value="${escaped(choice.value)}"${choice.selected ? ' selected' : ''}>${escaped(choice.text)}</option>`;
}

// planHtml is the plan: a button per file (a click shows it beside), the holes to fill, the
// notes and Apply; or the sentence the plan stopped with; or a word while it is made.
function planHtml(plan: PlanView | undefined): string {
  if (!plan) return '<p class="waiting">Making the plan…</p>';
  if ('stop' in plan) return `<p class="problem" data-key="stop">${escaped(plan.stop)}</p>`;
  const files = plan.files.map(file => `<li data-key="file:${escaped(file.path)}"><button type="button" class="file" data-show-file="${escaped(file.path)}">${escaped(file.line)}</button></li>`);
  const notes = plan.notes.map(note => `<p class="note">${escaped(note)}</p>`).join('');
  return `<ul class="files">${files.join('')}</ul><p class="holes">${escaped(plan.holes)}</p>${notes}`
    + '<button type="button" data-apply>Apply</button>';
}

// escaped is text made safe inside an element or a quoted attribute.
// Example: `"><script>` becomes `&quot;&gt;&lt;script&gt;`.
function escaped(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&#39;');
}
