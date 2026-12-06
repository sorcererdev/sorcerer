// The edits the generator window makes to a form (no editor code, so node's test runner covers
// it): the shapes the page posts, how each is checked, and what is sent to `spellbook.formEdit`.
//
// A control of the page holds its edit without the value (`data-edit`: `{"input":"fields",
// "row":0,"flag":"unique"}`); the page script adds the value the control shows now (`text` for a
// text box or a menu, `on` for a tick box) and posts it. A button's edit is whole.
//
// | page posts | `spellbook.formEdit` is sent |
// |---|---|
// | `{ input, text }` | the same |
// | `{ input, row, part, text }` | the same |
// | `{ input, row, flag, on }` | the same |
// | `{ input, add_row: true }`, `{ input, remove_row }` | the same |
// | `{ input, pick, on }` | the same |
// | `{ input, rename: { address }, text }` | `{ input, rename: { address, name: text } }` |
// | `{ input, put_back }` | the same |
// | `{ input, judge: { address }, text }` | `{ input, judge: { address, value: text } }` |

// The text of a text box or a menu: `""` empties it.
export interface TextEdit {
  input: string;
  text: string;
}

export interface PartEdit {
  input: string;
  row: number;
  part: string;
  text: string;
}

export interface FlagEdit {
  input: string;
  row: number;
  flag: string;
  on: boolean;
}

export interface AddRowEdit {
  input: string;
  add_row: true;
}

export interface RemoveRowEdit {
  input: string;
  remove_row: number;
}

export interface PickEdit {
  input: string;
  pick: number;
  on: boolean;
}

export interface RenameEdit {
  input: string;
  rename: { address: string };
  text: string;
}

export interface PutBackEdit {
  input: string;
  put_back: string;
}

export interface JudgeEdit {
  input: string;
  judge: { address: string };
  text: string;
}

// One edit as the page posts it.
export type PageEdit = TextEdit | PartEdit | FlagEdit | AddRowEdit | RemoveRowEdit | PickEdit | RenameEdit | PutBackEdit | JudgeEdit;

// An edit as a control holds it, before the page adds the value.
export type EditWithoutValue =
  | { input: string }
  | Omit<PartEdit, 'text'>
  | Omit<FlagEdit, 'on'>
  | AddRowEdit
  | RemoveRowEdit
  | Omit<PickEdit, 'on'>
  | Omit<RenameEdit, 'text'>
  | PutBackEdit
  | Omit<JudgeEdit, 'text'>;

// pageEditOf is the page's value as an edit, or undefined when it is none of the shapes above:
// the page is not trusted to send anything else. Only the fields of the shape are kept.
// Example: `{ input: 'fields', row: 0, flag: 'unique', on: true }` is a flag edit;
// `{ input: 'fields', row: '0', flag: 'unique', on: true }` and `{ input: 'fields', row: 0 }` are not.
export function pageEditOf(value: unknown): PageEdit | undefined {
  if (typeof value !== 'object' || value === null) return undefined;
  const given = value as Record<string, unknown>;
  const input = given.input;
  if (typeof input !== 'string') return undefined;
  return SHAPES.map(shape => shape(input, given)).find(edit => edit !== undefined);
}

type Shape = (input: string, given: Record<string, unknown>) => PageEdit | undefined;

const SHAPES: Shape[] = [textEditOf, partEditOf, flagEditOf, addRowEditOf, removeRowEditOf, pickEditOf, renameEditOf, putBackEditOf, judgeEditOf];

function textEditOf(input: string, given: Record<string, unknown>): TextEdit | undefined {
  return hasOnly(given, ['text']) && isText(given.text) ? { input, text: given.text } : undefined;
}

function partEditOf(input: string, given: Record<string, unknown>): PartEdit | undefined {
  return hasOnly(given, ['row', 'part', 'text']) && isIndex(given.row) && isText(given.part) && isText(given.text)
    ? { input, row: given.row, part: given.part, text: given.text } : undefined;
}

function flagEditOf(input: string, given: Record<string, unknown>): FlagEdit | undefined {
  return hasOnly(given, ['row', 'flag', 'on']) && isIndex(given.row) && isText(given.flag) && typeof given.on === 'boolean'
    ? { input, row: given.row, flag: given.flag, on: given.on } : undefined;
}

function addRowEditOf(input: string, given: Record<string, unknown>): AddRowEdit | undefined {
  return hasOnly(given, ['add_row']) && given.add_row === true ? { input, add_row: true } : undefined;
}

function removeRowEditOf(input: string, given: Record<string, unknown>): RemoveRowEdit | undefined {
  return hasOnly(given, ['remove_row']) && isIndex(given.remove_row) ? { input, remove_row: given.remove_row } : undefined;
}

function pickEditOf(input: string, given: Record<string, unknown>): PickEdit | undefined {
  return hasOnly(given, ['pick', 'on']) && isIndex(given.pick) && typeof given.on === 'boolean'
    ? { input, pick: given.pick, on: given.on } : undefined;
}

function renameEditOf(input: string, given: Record<string, unknown>): RenameEdit | undefined {
  return hasOnly(given, ['rename', 'text']) && isText(given.text) && isAddress(given.rename)
    ? { input, rename: { address: given.rename.address }, text: given.text } : undefined;
}

function putBackEditOf(input: string, given: Record<string, unknown>): PutBackEdit | undefined {
  return hasOnly(given, ['put_back']) && isText(given.put_back) ? { input, put_back: given.put_back } : undefined;
}

function judgeEditOf(input: string, given: Record<string, unknown>): JudgeEdit | undefined {
  return hasOnly(given, ['judge', 'text']) && isText(given.text) && isAddress(given.judge)
    ? { input, judge: { address: given.judge.address }, text: given.text } : undefined;
}

// hasOnly says whether the value has the keys named, and `input`, and no others.
function hasOnly(given: Record<string, unknown>, keys: string[]): boolean {
  const own = Object.keys(given).filter(key => key !== 'input');
  return own.length === keys.length && keys.every(key => key in given);
}

function isText(value: unknown): value is string {
  return typeof value === 'string';
}

function isIndex(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0;
}

function isAddress(value: unknown): value is { address: string } {
  if (typeof value !== 'object' || value === null) return false;
  return Object.keys(value).length === 1 && isText((value as { address?: unknown }).address);
}

// serverEditOf is what `spellbook.formEdit` takes for the edit: the page's `text` of a rename
// is the new `name`, and of a judgement its `value`.
export function serverEditOf(edit: PageEdit): Record<string, unknown> {
  if ('rename' in edit) return { input: edit.input, rename: { address: edit.rename.address, name: edit.text } };
  if ('judge' in edit) return { input: edit.input, judge: { address: edit.judge.address, value: edit.text } };
  return { ...edit };
}

// waitingWith is the edits kept for after the form reply that is out, with one more.
// 1. a text of an input replaces an earlier waiting text of the same input (only the last
//    counts, and no row or box is counted by it);
// 2. any other edit replaces the last waiting edit when both set the same cell, tick box, name
//    or judgement (the person is still typing in it); else it waits behind the rest, in order.
// A row edit waiting was made on the form shown, and no edit that shifts that input's rows waits
// ahead of it: the model locks the input from the moment such an edit is taken (generateModel.ts,
// `lockedBy`), so the row numbers a waiting edit carries are the server's when it is sent.
// Example: typing `a`, `ab` in one cell while a reply is out keeps one edit with `ab`.
export function waitingWith(waiting: PageEdit[], edit: PageEdit): PageEdit[] {
  if (isTextEdit(edit)) return [...waiting.filter(each => !(isTextEdit(each) && each.input === edit.input)), edit];
  const last = waiting.at(-1);
  const target = editTarget(edit);
  const replaces = last !== undefined && target !== undefined && editTarget(last) === target;
  return [...(replaces ? waiting.slice(0, -1) : waiting), edit];
}

export function isTextEdit(edit: PageEdit): edit is TextEdit {
  return Object.keys(edit).length === 2 && 'text' in edit;
}

// editTarget names what an edit sets, so two edits of the same thing can be told; undefined for
// an edit that changes the shape (a row added or removed, a name put back).
function editTarget(edit: PageEdit): string | undefined {
  if ('part' in edit) return JSON.stringify(['part', edit.input, edit.row, edit.part]);
  if ('flag' in edit) return JSON.stringify(['flag', edit.input, edit.row, edit.flag]);
  if ('pick' in edit) return JSON.stringify(['pick', edit.input, edit.pick]);
  if ('rename' in edit) return JSON.stringify(['rename', edit.input, edit.rename.address]);
  if ('judge' in edit) return JSON.stringify(['judge', edit.input, edit.judge.address]);
  return undefined;
}
