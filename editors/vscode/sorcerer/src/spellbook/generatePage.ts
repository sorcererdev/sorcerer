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
//   on the buttons, the filter box and a menu's `new…`;
// - `data-edit` on a tick box too: the script posts it with `on` filled from the box; and on the
//   buttons of a list or of the tables (add a row, remove, put back), which post it as it is.
import type { CellView, ColumnView, FlagCellView, JudgementView, OptionView, PickView, RowView, RowsView, TableView, TablesView } from './generateControls';
import type { EditWithoutValue } from './generateEdits';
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
    `<main id="generate" data-focus="${escaped(view.focus ?? '')}" data-focus-cell="${escaped(view.focusCell ?? '')}">${formHtml(view)}</main>`,
    `<script nonce="${escaped(nonce)}" src="${escaped(scriptUri)}"></script>`,
    '</body>',
    '</html>',
  ].join('\n');
}

// formHtml is what `<main>` holds: the generator list while none is picked, else the form and
// the plan side by side. The panel posts it after each change and the script swaps it in.
export function formHtml(view: ViewModel): string {
  if (view.generators) return generatorsHtml(view.filter, view.generators);
  return `<div class="window"><section class="form">${formPartHtml(view)}</section><section class="plan">${planHtml(view.plan, view.stop)}</section></div>`;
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
  const label = hasLabelledBox(input) ? `<label for="${id}">${escaped(input.label)}</label>` : `<span class="label">${escaped(input.label)}</span>`;
  return `<div class="input" data-key="row:${escaped(input.name)}">${label}`
    + `<div class="control">${controlHtml(input, id)} ${hints}${read}</div></div>`;
}

// hasLabelledBox says whether the input is one box or menu its label can name; a table of rows,
// tick boxes and tables are not.
function hasLabelledBox(input: InputView): boolean {
  return input.control === 'text' || input.control === 'menu';
}

function controlHtml(input: InputView, id: string): string {
  if (input.rows) return lockable(input, rowsHtml(input, input.rows));
  if (input.picks) return lockable(input, picksHtml(input, input.picks));
  if (input.tables) return lockable(input, tablesHtml(input, input.tables));
  const shared = `id="${id}" data-input="${escaped(input.name)}" data-edit="${escaped(JSON.stringify(input.edit))}"${input.problem ? ' class="has-problem"' : ''}`;
  if (input.control === 'menu') return `<select ${shared}>${(input.choices ?? []).map(optionHtml).join('')}</select>`;
  return `<input id="${id}" type="text" data-input="${escaped(input.name)}" data-edit="${escaped(JSON.stringify(input.edit))}" value="${escaped(input.value)}"${input.problem ? ' class="has-problem"' : ''}>`;
}

// lockable is a rows, tick boxes or tables control in a fieldset that disables every control in
// it while the input is locked (an edit that shifts its rows is out).
function lockable(input: InputView, html: string): string {
  return `<fieldset class="many" data-key="many"${input.locked ? ' disabled' : ''}>${html}</fieldset>`;
}

// ---- a list's rows ----

// rowsHtml is a list as a table: a heading for each part and flag, a row for each item, and a
// button to add a row. A cell that does not apply to its row is empty and out of the Tab order,
// so Tab goes from each cell that takes text to the next.
function rowsHtml(input: InputView, rows: RowsView): string {
  const heads = [...rows.columns, ...rows.flags].map(head => `<th${head.help ? ` title="${escaped(head.help)}"` : ''}>${escaped(head.label)}</th>`);
  const body = rows.rows.map((row, index) => rowHtml(input, row, index)).join('');
  return `<table class="rows"><thead><tr>${heads.join('')}<th></th></tr></thead><tbody>${body}</tbody></table>`
    + `<button type="button" data-edit="${editAttribute(rows.add)}">Add a row</button>`;
}

function rowHtml(input: InputView, row: RowView, index: number): string {
  const cells = row.cells.map(cell => cellHtml(input, cell, index)).join('');
  const flags = row.flags.map(flag => flagHtml(input, flag, index)).join('');
  return `<tr data-key="item:${index}">${cells}${flags}<td data-key="remove"><button type="button" data-edit="${editAttribute(row.remove)}">Remove</button></td></tr>`;
}

function cellHtml(input: InputView, cell: CellView, row: number): string {
  const key = `cell:${row}:${escaped(cell.part)}`;
  if (!cell.applies) return `<td data-key="${key}" tabindex="-1"></td>`;
  return `<td data-key="${key}">${cellBoxHtml(input, cell, row)}</td>`;
}

// cellBoxHtml is a part's box: a menu of its choices, or a text box (with a list of the words it
// suggests, which it takes or not).
function cellBoxHtml(input: InputView, cell: CellView, row: number): string {
  const shared = `data-input="${escaped(input.name)}" data-key="box:${row}:${escaped(cell.part)}" data-edit="${editAttribute(cell.edit)}" aria-label="${escaped(cell.label)}"`
    + (cell.problem ? ` class="has-problem" title="${escaped(cell.problem)}"` : '');
  if (cell.options) return `<select ${shared}>${cell.options.map(optionViewHtml).join('')}</select>`;
  const list = `suggest-${escaped(input.name)}-${row}-${escaped(cell.part)}`;
  const suggest = cell.suggestions ? `<datalist id="${list}">${cell.suggestions.map(word => `<option value="${escaped(word)}"></option>`).join('')}</datalist>` : '';
  return `<input type="text" ${shared} value="${escaped(cell.value)}"${cell.suggestions ? ` list="${list}"` : ''}>${suggest}`;
}

function flagHtml(input: InputView, flag: FlagCellView, row: number): string {
  const key = `flag:${row}:${escaped(flag.flag)}`;
  if (!flag.applies) return `<td data-key="${key}" tabindex="-1"></td>`;
  return `<td data-key="${key}"><input type="checkbox" data-input="${escaped(input.name)}" data-key="box:${key}" data-edit="${editAttribute(flag.edit)}" aria-label="${escaped(flag.label)}"${flag.on ? ' checked' : ''}></td>`;
}

// ---- tick boxes ----

// picksHtml is a tick box for each item with the word the server gives its state (`new`,
// `left out`, `made`). A made item is ticked and cannot be changed.
function picksHtml(input: InputView, picks: PickView[]): string {
  const items = picks.map((pick, index) =>
    `<li data-key="pick:${index}"><label><input type="checkbox" data-input="${escaped(input.name)}" data-key="box:pick:${index}" data-edit="${editAttribute(pick.edit)}"`
    + `${pick.checked ? ' checked' : ''}${pick.made ? ' disabled' : ''}> ${escaped(pick.label)}</label> <span class="state">${escaped(pick.state)}</span></li>`);
  return `<ul class="picks">${items.join('')}</ul>`;
}

// ---- tables ----

// tablesHtml is the record's line, then each table: its name, its columns and its judgements.
// Every name is a text box; a name that was renamed or came from the record has a button to put
// back the name the rules give.
function tablesHtml(input: InputView, tables: TablesView): string {
  const record = tables.record.map(line => `<p class="note">${escaped(line)}</p>`).join('');
  return `<div class="tables">${record}${tables.tables.map(table => tableHtml(input, table)).join('')}</div>`;
}

function tableHtml(input: InputView, table: TableView): string {
  const columns = table.columns.map(column => columnHtml(input, column)).join('');
  const judgements = table.judgements.map(judgement => judgementHtml(input, judgement)).join('');
  return `<section class="table" data-key="table:${escaped(table.address)}" data-address="${escaped(table.address)}">`
    + `<h3>${nameBoxHtml(input, table.address, table.name, table.edit)} <span class="note">${escaped(table.note)}</span>${putBackHtml(table.putBack)}</h3>`
    + `<table class="columns"><tbody>${columns}</tbody></table>${judgements}</section>`;
}

function columnHtml(input: InputView, column: ColumnView): string {
  return `<tr data-key="column:${escaped(column.address)}" data-address="${escaped(column.address)}"><td>${nameBoxHtml(input, column.address, column.name, column.edit)}</td>`
    + `<td class="kind">${escaped(column.kind)}</td><td class="note">${escaped(column.note)}</td><td>${putBackHtml(column.putBack)}</td></tr>`;
}

function judgementHtml(input: InputView, judgement: JudgementView): string {
  return `<p class="judgement" data-key="judgement:${escaped(judgement.address)}" data-address="${escaped(judgement.address)}">${escaped(judgement.text)} `
    + `<select data-input="${escaped(input.name)}" data-key="box:judgement:${escaped(judgement.address)}" data-edit="${editAttribute(judgement.edit)}" aria-label="${escaped(judgement.text)}">`
    + `${judgement.options.map(optionViewHtml).join('')}</select> <span class="note">${escaped(judgement.note)}</span></p>`;
}

function nameBoxHtml(input: InputView, address: string, name: string, edit: EditWithoutValue): string {
  return `<input type="text" data-input="${escaped(input.name)}" data-key="box:name:${escaped(address)}" data-edit="${editAttribute(edit)}" value="${escaped(name)}" aria-label="${escaped(address)}">`;
}

function putBackHtml(edit: EditWithoutValue | undefined): string {
  return edit ? ` <button type="button" class="link" data-edit="${editAttribute(edit)}">put back</button>` : '';
}

function optionViewHtml(option: OptionView): string {
  return `<option value="${escaped(option.value)}"${option.selected ? ' selected' : ''}>${escaped(option.text)}</option>`;
}

// editAttribute is an edit as the text of a `data-edit` attribute.
function editAttribute(edit: EditWithoutValue): string {
  return escaped(JSON.stringify(edit));
}

function optionHtml(choice: ChoiceView): string {
  if (choice.typeNew) return `<option value="" data-type-new>${escaped(choice.text)}</option>`;
  return `<option value="${escaped(choice.value)}"${choice.selected ? ' selected' : ''}>${escaped(choice.text)}</option>`;
}

// planHtml is the plan: a button per file (a click shows it beside), the holes to fill, the
// notes and Apply; or the sentence the plan stopped with and a button that makes it again (it
// posts Apply, which on a stopped plan asks for the plan); or a word while it is made. Beside a
// form that stopped (`formStop`, its sentence) no plan is made, so nothing is said.
function planHtml(plan: PlanView | undefined, formStop: string | undefined): string {
  if (!plan) return formStop === undefined ? '<p class="waiting">Making the plan…</p>' : '';
  if ('stop' in plan) return `<p class="problem" data-key="stop">${escaped(plan.stop)}</p><button type="button" class="link" data-apply>Make the plan again</button>`;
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
