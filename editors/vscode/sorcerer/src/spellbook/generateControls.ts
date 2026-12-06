// What the window draws for the three controls that are more than a box: a list's rows, tick
// boxes over a root's items, and a tables input (no editor code, so node's test runner covers
// it). The server describes each (`describe_form.rs`, `tables_form.rs`); here each becomes the
// parts of a page: every cell, tick box and name with the edit it makes. The server words
// everything, the cut of a row's cells and which cells apply excepted.
import type { Choice } from './generateModel';
import type { EditWithoutValue } from './generateEdits';

// ---- what the server sends ----

export interface FormPart {
  name: string;
  label: string;
  help?: string | null;
  control: 'text' | 'menu';
  choices?: Choice[];
  suggest?: Choice[];
  required?: boolean;
  applies_when?: Record<string, string[]>;
}

export interface FormFlag {
  name: string;
  label: string;
  help?: string | null;
  word?: string;
  applies_when?: Record<string, string[]>;
}

export interface FormItem {
  parts: Record<string, string>;
  flags: Record<string, boolean>;
  problem: string | null;
}

export interface FormPick {
  name: string;
  label: string;
  state: 'new' | 'left out' | 'made' | string;
}

export interface FormColumn {
  address: string;
  name: string;
  proposed: string;
  shown: string;
  nullable: boolean;
  target: string;
  status: string;
  note: string;
}

export interface FormJudgement {
  address: string;
  field: string;
  type: string;
  choice: string;
  choices: Choice[];
  status: string;
  note: string;
}

export interface FormTable {
  address: string;
  name: string;
  proposed: string;
  status: string;
  note: string;
  columns: FormColumn[];
  judgements: FormJudgement[];
}

export interface FormRecord {
  path: string;
  age: 'none' | 'current' | 'stale' | 'broken' | string;
  why?: string;
  dropped?: string[];
}

// ---- what the page is drawn from ----

export interface OptionView {
  value: string;
  text: string;
  selected: boolean;
}

// One cell of a row. `applies` is false for a cell the row's other parts leave out (the
// target of a field that is not a reference): the page draws it empty and out of the Tab order.
export interface CellView {
  part: string;
  label: string;
  applies: boolean;
  value: string;
  options?: OptionView[];
  suggestions?: string[];
  problem?: string;
  edit: EditWithoutValue;
}

export interface FlagCellView {
  flag: string;
  label: string;
  applies: boolean;
  on: boolean;
  edit: EditWithoutValue;
}

export interface RowView {
  cells: CellView[];
  flags: FlagCellView[];
  remove: EditWithoutValue;
}

export interface RowsView {
  columns: { name: string; label: string; help?: string }[];
  flags: { name: string; label: string; help?: string }[];
  rows: RowView[];
  add: EditWithoutValue;
}

export interface PickView {
  name: string;
  label: string;
  state: string;
  checked: boolean;
  made: boolean;
  edit: EditWithoutValue;
}

export interface JudgementView {
  address: string;
  text: string;
  note: string;
  options: OptionView[];
  edit: EditWithoutValue;
}

export interface ColumnView {
  address: string;
  name: string;
  kind: string;
  note: string;
  edit: EditWithoutValue;
  putBack?: EditWithoutValue;
}

export interface TableView {
  address: string;
  name: string;
  note: string;
  edit: EditWithoutValue;
  putBack?: EditWithoutValue;
  columns: ColumnView[];
  judgements: JudgementView[];
}

export interface TablesView {
  record: string[];
  tables: TableView[];
}

// ---- rows ----

// rowsView is a list as a table: a column for each part, a checkbox column for each flag, and
// a row for each item; each cell holds the edit that sets it.
// Example: `title:text:unique` over the parts name, kind, target and the flags unique,
// optional is one row with the cells title, text and an empty target (a text field points to
// nothing), and the unique box ticked.
export function rowsView(input: string, parts: FormPart[], flags: FormFlag[], items: FormItem[]): RowsView {
  return {
    columns: parts.map(part => ({ name: part.name, label: part.label, ...(part.help ? { help: part.help } : {}) })),
    flags: flags.map(flag => ({ name: flag.name, label: flag.label, ...(flag.help ? { help: flag.help } : {}) })),
    rows: items.map((item, row) => rowView(input, parts, flags, item, row)),
    add: { input, add_row: true },
  };
}

function rowView(input: string, parts: FormPart[], flags: FormFlag[], item: FormItem, row: number): RowView {
  return {
    cells: parts.map((part, index) => cellView(input, part, item, row, index === 0)),
    flags: flags.map(flag => ({
      flag: flag.name, label: flag.label, applies: applies(flag.applies_when, item), on: item.flags[flag.name] === true,
      edit: { input, row, flag: flag.name },
    })),
    remove: { input, remove_row: row },
  };
}

// cellView is one part of a row. The row's problem is the first cell's: it underlines the
// item's name.
function cellView(input: string, part: FormPart, item: FormItem, row: number, first: boolean): CellView {
  const value = item.parts[part.name] ?? '';
  return {
    part: part.name, label: part.label, applies: applies(part.applies_when, item), value,
    ...(part.control === 'menu' ? { options: optionsOf(part.choices ?? [], value, part.required !== true) } : {}),
    ...(part.control === 'text' && (part.suggest ?? []).length > 0 ? { suggestions: (part.suggest ?? []).map(choice => choice.value) } : {}),
    ...(first && item.problem ? { problem: item.problem } : {}),
    edit: { input, row, part: part.name },
  };
}

// applies says whether a cell is drawn for an item: every part its `applies_when` names holds
// one of the values listed. No `applies_when` is every item.
// Example: `{ kind: ['ref'] }` holds for an item whose kind is `ref`, and not for `text`.
function applies(appliesWhen: Record<string, string[]> | undefined, item: FormItem): boolean {
  return Object.entries(appliesWhen ?? {}).every(([part, values]) => values.includes(item.parts[part] ?? ''));
}

// optionsOf is a menu's options with the one holding `value` selected; a value that is none of
// them is listed too, so what the item says is never hidden. An empty value is listed as
// `choose…` when it must be filled and as `(none)` when it need not be.
function optionsOf(choices: Choice[], value: string, mayBeEmpty: boolean): OptionView[] {
  const option = (each: string, text: string): OptionView => ({ value: each, text, selected: each === value });
  const emptyText = mayBeEmpty ? '(none)' : value === '' ? 'choose…' : undefined;
  const empty = emptyText === undefined ? [] : [option('', emptyText)];
  const unlisted = value !== '' && !choices.some(choice => choice.value === value) ? [option(value, value)] : [];
  return [...empty, ...choices.map(choice => option(choice.value, choice.label || choice.value)), ...unlisted];
}

// ---- tick boxes ----

// picksView is one tick box for each item, counted from 0 over every item the form shows (the
// made ones too, as the server counts them). A box is ticked when its name is in the input's
// comma text; a made item is ticked, cannot be changed and says `made`.
// Example: items add_entry (new) and log_set (made) with the value `add_entry` are ticked
// both, the second disabled.
export function picksView(input: string, items: FormPick[], value: string): PickView[] {
  const ticked = value.split(',').map(name => wordsOf(name.trim())).filter(words => words.length > 0);
  return items.map((item, index) => ({
    name: item.name, label: item.label, state: item.state,
    made: item.state === 'made', checked: item.state === 'made' || ticked.some(words => sameWords(words, wordsOf(item.name))),
    edit: { input, pick: index },
  }));
}

// wordsOf is a name's words in lower case, however it is written: `_`, `-` and spaces separate
// words, and so does a capital letter after a small one or a digit (`HTTPServer` is http,
// server), as the server compares names (`name_forms.rs`).
// Example: `AddEntry`, `add_entry` and `add-entry` are all `add`, `entry`; `addentry` is one word.
function wordsOf(name: string): string[] {
  return name.split(/[_\- ]/).flatMap(caseWords).map(word => word.toLowerCase());
}

function caseWords(piece: string): string[] {
  const chars = [...piece];
  const startsWord = (i: number): boolean => {
    const [before, here, next] = [chars[i - 1], chars[i], chars[i + 1]];
    const isUpper = (c: string | undefined) => c !== undefined && c !== c.toLowerCase();
    const isLower = (c: string | undefined) => c !== undefined && c !== c.toUpperCase();
    return isUpper(here) && (isLower(before) || /[0-9]/.test(before) || (isUpper(before) && isLower(next)));
  };
  return chars.reduce<string[]>((words, char, i) => (words.length > 0 && !startsWord(i) ? [...words.slice(0, -1), words[words.length - 1] + char] : [...words, char]), []);
}

function sameWords(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((word, i) => word === b[i]);
}

// ---- tables ----

// tablesView is what the tables input shows: the record the names were seeded from, and each
// table with its columns and judgements. A name that was renamed, or came from the record, can
// be put back to the one the rules propose.
export function tablesView(input: string, record: FormRecord | null | undefined, tables: FormTable[] | undefined): TablesView {
  return { record: recordLines(record), tables: (tables ?? []).map(table => tableView(input, table)) };
}

function tableView(input: string, table: FormTable): TableView {
  return {
    address: table.address, name: table.name, note: table.note,
    edit: { input, rename: { address: table.address } },
    ...putBackOf(input, table),
    columns: table.columns.map(column => ({
      address: column.address, name: column.name, note: column.note,
      kind: columnKindText(column),
      edit: { input, rename: { address: column.address } },
      ...putBackOf(input, column),
    })),
    judgements: table.judgements.map(judgement => ({
      address: judgement.address, text: `${judgement.field}: ${judgement.type}`, note: judgement.note,
      options: judgement.choices.map(choice => ({ value: choice.value, text: choice.label || choice.value, selected: choice.value === judgement.choice })),
      edit: { input, judge: { address: judgement.address } },
    })),
  };
}

// putBackOf is the edit that puts a name back, for a name the person renamed or the record
// gave; none for a name the rules gave.
function putBackOf(input: string, named: { address: string; status: string }): { putBack?: EditWithoutValue } {
  return named.status === 'renamed' || named.status === 'from the record' ? { putBack: { input, put_back: named.address } } : {};
}

// recordLines is the sentence on the record the tables were seeded from, then what it dropped.
function recordLines(record: FormRecord | null | undefined): string[] {
  if (!record) return [];
  const first = recordText(record);
  const dropped = record.dropped ?? [];
  return [first, ...(dropped.length > 0 ? [leftOutOfRecordText(dropped)] : [])];
}

function recordText(record: FormRecord): string {
  if (record.age === 'none') return `No record yet: ${record.path}`;
  if (record.age === 'current') return `Record: ${record.path}`;
  return `Record not used (${record.age}): ${record.path}${record.why ? `. ${record.why}` : ''}`;
}

// columnKindText is a column's kind as the screen shows it: `int`, `text?` (may be empty),
// `ref → users` (points to a table).
function columnKindText(column: FormColumn): string {
  return `${column.shown}${column.nullable ? '?' : ''}${column.target ? ` → ${column.target}` : ''}`;
}

function leftOutOfRecordText(dropped: string[]): string {
  return `Left out of the record: ${dropped.join(', ')}`;
}
