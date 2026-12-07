// The generator window's state and decisions (no editor code, so node's test runner covers
// it): what each thing the person does in the page asks of the server, what each reply changes,
// and the view model the page is drawn from. generatePanel.ts sends the calls and posts the view
// model; generatePage.ts turns it into HTML.
//
// The server decides and words everything: `spellbook.form` and `spellbook.formEdit` answer
// with the form, an opaque `given` (what the person has edited, sent back with the next edit and
// never read here) and `plan_inputs` (what `spellbook.plan` is made from).
import { type FormFlag, type FormItem, type FormPart, type FormPick, type FormRecord, type FormTable, type PickView, picksView, type RowsView, rowsView, type TablesView, tablesView } from './generateControls';
import { isTextEdit, type PageEdit, pageEditOf, serverEditOf, waitingWith } from './generateEdits';
import { fileItems, type Plan } from './plan';
import { recentFirst } from './recentGenerators';

// A generator of the window's list, as `spellbook.generators` sends it.
export interface GeneratorEntry {
  id: string;
  name: string;
  summary: string;
}

// One choice of a menu: its value, and the words shown for it when they differ.
export interface Choice {
  value: string;
  label?: string;
}

// One input of the form, as the server describes it (`describe_form.rs`). A `rows` input has its
// parts, flags and items, a `picks` input its items, a `tables` input its record and tables
// (generateControls.ts draws each).
export interface FormInput {
  name: string;
  label: string;
  help: string;
  control: 'text' | 'menu' | 'rows' | 'picks' | 'tables' | string;
  value: string;
  default_uses: string[];
  optional: boolean;
  problem: string | null;
  read?: { lines: string[]; problems: string[] };
  not_read?: string;
  note?: string;
  choices?: Choice[];
  allow_new?: boolean;
  new?: boolean;
  format?: string;
  parts?: FormPart[];
  flags?: FormFlag[];
  items?: (FormItem | FormPick)[];
  record?: FormRecord | null;
  tables?: FormTable[];
}

// What the page posts. Anything else it posts is ignored (see pageEventOf).
export type PageEvent =
  | { edit: PageEdit }
  | { pick: string }
  | { filter: string }
  | { focus: string }
  | { cell: string }
  | { typeNew: string }
  | { apply: true }
  | { showFile: string }
  | { close: true }
  | { change: true };

// One request to the server.
export interface ServerCall {
  command: 'spellbook.form' | 'spellbook.formEdit' | 'spellbook.plan' | 'spellbook.apply';
  arguments: unknown[];
}

// The window as it stands. Every call takes the next `generation`; a reply counts only when it
// answers the newest call (`asked` says which command that was, while it is out).
export interface GenerateState {
  generators: GeneratorEntry[];
  filter: string;
  picked?: string;
  given: unknown;
  inputs: FormInput[];
  planInputs: Record<string, string>;
  // the last plan reply: a plan, or the sentence it stopped with
  plan?: Plan | { stop: string };
  // the generation of the form the plan answers (set when its reply is taken)
  planFor?: number;
  focus?: string;
  generation: number;
  asked?: 'form' | 'plan' | 'apply';
  // the generation of the form drawn now
  formDrawn?: number;
  // the sentence the form stopped with (a generator that does not load, a `given` of another version)
  formStop?: string;
  // the inputs the person has edited: a default stops being "follows" once typed over
  edited: string[];
  // edits made while a form reply was out: each waits for the `given` that reply carries
  unsent: PageEdit[];
  // Apply was asked before the plan of the last edit came
  applyWanted: boolean;
  // the control that has the focus inside the focused input (a cell of a row: its `data-key`)
  focusCell?: string;
  // the inputs drawn inert: an edit that shifts a table's rows (a row added or removed, a name
  // put back) is out or waiting, and no edit may be made against row numbers the server no
  // longer has; a text edit locks the tick boxes, whose items follow the root. The reply drawn
  // unlocks them.
  locked: string[];
  // the form of the last reply that was taken but not drawn, because edits waited behind it:
  // the last good form, drawn if the edit after it is refused
  latest?: { inputs: FormInput[]; planInputs: Record<string, string>; generation: number };
  // the menu whose `new…` was picked, drawn as a text box until the focus leaves it
  typingNew?: string;
  // the status view's window leaves the first hole's file closed
  openFirstHole?: false;
}

// What the page is drawn from.
export interface ViewModel {
  // the generators to pick from, narrowed by the filter; absent once one is picked
  generators?: GeneratorEntry[];
  filter: string;
  generator?: { id: string; name: string };
  form: InputView[];
  stop?: string;
  plan?: PlanView;
  focus?: string;
  focusCell?: string;
  help: string;
}

// One input as the page draws it: a text box or a menu, the grey words after it, its problem,
// and for a root, what was read of it (dimmed under it).
export interface InputView {
  name: string;
  label: string;
  control: 'text' | 'menu' | 'rows' | 'picks' | 'tables';
  value: string;
  hints: string[];
  problem?: string;
  choices?: ChoiceView[];
  read?: string[];
  edit: { input: string };
  // drawn inert while an edit that shifts its rows is out
  locked?: true;
  // a list's rows, tick boxes or tables, for the control of that name
  rows?: RowsView;
  picks?: PickView[];
  tables?: TablesView;
}

export interface ChoiceView {
  value: string;
  text: string;
  selected: boolean;
  typeNew?: true;
}

// The plan beside the form: each file as the plan preview words it, the holes left to fill and
// the plan's notes; or the sentence the plan stopped with.
export type PlanView = { files: { line: string; path: string }[]; holes: string; notes: string[] } | { stop: string };

// startState is the window before anything is picked: the generators, the recent ones first.
// `openFirstHole: false` (the status view's) has the apply leave the first hole's file closed.
export function startState(generators: GeneratorEntry[], recent: readonly string[], openFirstHole?: false): GenerateState {
  return {
    generators: recentFirst(generators, recent), filter: '', given: {}, inputs: [], planInputs: {},
    generation: 0, edited: [], unsent: [], locked: [], applyWanted: false, openFirstHole,
  };
}

// openOn picks a generator with some inputs given (a code action's root, a keybinding's args):
// the form is asked with them, and they count as typed. `here` is the editor's file, from the
// project's root with `/`, whose feature or root a menu preselects.
// Example: openOn(state, 'persistence', { root: 'Workout' }, null) asks
// `spellbook.form ['persistence', { root: 'Workout' }, null]`.
export function openOn(state: GenerateState, generator: string, inputs: Record<string, string>, here: string | null): { state: GenerateState; call: ServerCall } {
  const generation = state.generation + 1;
  return {
    state: {
      ...state, picked: generator, given: {}, inputs: [], planInputs: {}, plan: undefined, planFor: undefined, formDrawn: undefined,
      formStop: undefined, edited: Object.keys(inputs), unsent: [], locked: [], latest: undefined, applyWanted: false, typingNew: undefined, focus: undefined, focusCell: undefined,
      generation, asked: 'form',
    },
    call: { command: 'spellbook.form', arguments: [generator, inputs, here] },
  };
}

// callFor is what one page event does: the state after it, and the call it asks, if any.
// 1. a pick asks the generator's form; `change` goes back to the list;
// 2. an edit is sent with the `given` of the last reply, or waits while a form reply is out;
// 3. Apply applies the plan when it is the plan of the form shown, else waits for it; on a plan
//    that stopped it asks for the plan again;
// 4. the filter, the focus and `new…` only change what is drawn; a focus already held changes
//    nothing, and the same state comes back (the panel then draws nothing);
// 5. while an apply is out, only the filter and the focus are taken: the files are being
//    written, and the window closes once they are (even when its panel was closed meanwhile,
//    onPanelClosed).
// Showing a file and closing are the panel's, and change nothing here.
export function callFor(state: GenerateState, event: PageEvent, here: string | null): { state: GenerateState; call?: ServerCall } {
  if ('focus' in event) return { state: focused(state, event.focus) };
  if ('cell' in event) return { state: state.focusCell === event.cell ? state : { ...state, focusCell: event.cell } };
  if ('filter' in event) return { state: { ...state, filter: event.filter } };
  if (state.asked === 'apply') return { state };
  if ('pick' in event) return openOn(state, event.pick, {}, here);
  if ('change' in event) return { state: { ...startState(state.generators, [], state.openFirstHole), generation: state.generation + 1 } };
  if ('edit' in event) return edited(state, event.edit, here);
  if ('apply' in event) return applied(state);
  if ('typeNew' in event) return { state: { ...state, typingNew: event.typeNew, focus: event.typeNew } };
  return { state };
}

// focused is the state with the focus on `input`; leaving the menu whose `new…` is typed draws
// it as a menu again. The same focus gives the same state back.
function focused(state: GenerateState, input: string): GenerateState {
  const typingNew = state.typingNew === input ? state.typingNew : undefined;
  if (state.focus === input && state.typingNew === typingNew) return state;
  return { ...state, focus: input, typingNew, focusCell: state.focus === input ? state.focusCell : undefined };
}

// edited sends the edit, or keeps it for after the form reply that is out (that reply carries
// the `given` it must be sent with; see waitingWith for which waiting edits a later one replaces). An
// edit drops an Apply waiting for its plan, so nothing is applied the person has not seen.
function edited(state: GenerateState, edit: PageEdit, here: string | null): { state: GenerateState; call?: ServerCall } {
  if (!state.picked || state.asked === 'apply' || isRefusedWhileLocked(state, edit)) return { state };
  const marked = { ...state, edited: [...new Set([...state.edited, edit.input])], applyWanted: false, locked: lockedBy(state, edit) };
  if (state.asked === 'form') return { state: { ...marked, unsent: waitingWith(marked.unsent, edit) } };
  return formEditCall(marked, edit, here);
}

// isRefusedWhileLocked says whether the edit is not taken: its input is locked, so the page
// that sent it showed row numbers the server no longer has (a second click on Remove).
function isRefusedWhileLocked(state: GenerateState, edit: PageEdit): boolean {
  return state.locked.includes(edit.input) && !isTextEdit(edit);
}

// lockedBy is the inputs locked once the edit is taken: the input of an edit that shifts rows
// (a row added or removed, a name put back), and after a text every tick box input and every
// list the person has not edited yet, since the root may change the items and the rows a list
// takes from the root's record.
function lockedBy(state: GenerateState, edit: PageEdit): string[] {
  const more = isTextEdit(edit)
    ? state.inputs.filter(input => input.control === 'picks' || (input.control === 'rows' && !state.edited.includes(input.name))).map(input => input.name)
    : 'add_row' in edit || 'remove_row' in edit || 'put_back' in edit ? [edit.input] : [];
  return [...new Set([...state.locked, ...more])];
}

function formEditCall(state: GenerateState, edit: PageEdit, here: string | null): { state: GenerateState; call: ServerCall } {
  return {
    state: { ...state, generation: state.generation + 1, asked: 'form' },
    call: { command: 'spellbook.formEdit', arguments: [state.picked, state.given, here, serverEditOf(edit)] },
  };
}

// applied asks `spellbook.apply` when the plan shown is the plan of the form shown; a form that
// stopped applies nothing (its sentence is on screen); otherwise Apply waits for the plan.
// Apply on a plan that stopped (or an apply that stopped: the server keeps a plan ten minutes)
// applies nothing and forgets it, so the plan is due again and the panel asks it at once; the
// new plan is shown, and applied only by the next Apply.
function applied(state: GenerateState): { state: GenerateState; call?: ServerCall } {
  if (state.asked === 'apply' || !state.picked || state.formStop !== undefined) return { state };
  if (!planIsCurrent(state)) return { state: { ...state, applyWanted: true } };
  if (!state.plan || 'stop' in state.plan) return { state: { ...state, plan: undefined, planFor: undefined } };
  const options = state.openFirstHole === false ? [{ open_first_hole: false }] : [];
  return {
    state: { ...state, generation: state.generation + 1, asked: 'apply', applyWanted: false },
    call: { command: 'spellbook.apply', arguments: [state.plan.id, ...options] },
  };
}

// planIsCurrent says whether the plan answers the form drawn, with no edit out or waiting.
function planIsCurrent(state: GenerateState): boolean {
  return state.plan !== undefined && state.planFor === state.formDrawn && state.asked !== 'form' && state.unsent.length === 0;
}

// nextCall is the call due once a reply has come: the first edit that waited, else an Apply
// that waited for this plan. A waiting Apply whose plan stopped is dropped and the stop kept:
// its sentence and Make the plan again are shown (only an Apply the person presses on a stop
// asks for the plan again).
export function nextCall(state: GenerateState, here: string | null): { state: GenerateState; call?: ServerCall } {
  if (state.asked) return { state };
  const [first, ...rest] = state.unsent;
  if (first) return formEditCall({ ...state, unsent: rest }, first, here);
  if (!state.applyWanted || !planIsCurrent(state)) return { state };
  return state.plan && 'stop' in state.plan ? { state: { ...state, applyWanted: false } } : applied(state);
}

// planDue says whether the form drawn has no plan yet: a generator is picked, its form did not
// stop, and no call is out or waiting.
export function planDue(state: GenerateState): boolean {
  return state.picked !== undefined && state.formDrawn !== undefined && state.formStop === undefined
    && !state.asked && state.unsent.length === 0 && state.planFor !== state.formDrawn;
}

// planCall asks the plan of the form drawn, from `plan_inputs` alone; undefined when no plan is
// due.
// Example: a form whose `plan_inputs` are { model: 'task', plural: 'tasks' } asks
// `spellbook.plan ['crud', { model: 'task', plural: 'tasks' }]`.
export function planCall(state: GenerateState): { state: GenerateState; call: ServerCall } | undefined {
  if (!planDue(state)) return undefined;
  return {
    state: { ...state, generation: state.generation + 1, asked: 'plan' },
    call: { command: 'spellbook.plan', arguments: [state.picked, state.planInputs] },
  };
}

// plansNoLongerShown is, of the plans whose files were shown beside the window, those it no
// longer shows: their preview tabs would show an older plan's text under the same file name.
// The plan drawn is kept, and so is every one while no plan reply has come since (an edit
// leaves the last plan on screen until the next is made).
// Example: with p1 and p2 shown and the plan p2 drawn, p1.
export function plansNoLongerShown(state: GenerateState, shown: readonly string[]): string[] {
  if (!state.plan) return [];
  const drawnPlan = 'id' in state.plan ? state.plan.id : undefined;
  return shown.filter(id => id !== drawnPlan);
}

// How closing the panel ends the window: at once, or, while an apply is out, with the apply's
// reply. The files are being written then, and what follows an apply (the hole session, the
// status asked again, a file the apply refused) must still run; only the drawing stops.
export type OnPanelClosed = 'end now' | 'end with the apply';

export function onPanelClosed(state: GenerateState): OnPanelClosed {
  return state.asked === 'apply' ? 'end with the apply' : 'end now';
}

// afterReply is the state once the reply to call number `generation` has come. A reply to an
// older call (an edit, a pick or a plan was asked since) is dropped: the state comes back as it
// was, so an old reply never draws over a newer one.
// 1. a form reply gives the new `given`; its form is drawn unless edits wait (the person has
//    typed since, and the next reply draws them);
// 2. a plan reply is the plan, or its stop;
// 3. an apply that stopped shows its sentence where the plan was.
export function afterReply(state: GenerateState, generation: number, reply: unknown): GenerateState {
  if (generation !== state.generation || !state.asked) return state;
  const answered = { ...state, asked: undefined };
  if (state.asked === 'form') return formAfter(answered, generation, reply);
  // a plan reply that counts was asked of the form drawn now: nothing was asked since
  if (state.asked === 'plan') return { ...answered, plan: isStop(reply) ? reply : reply as Plan, planFor: state.formDrawn };
  return isStop(reply) ? { ...answered, plan: reply } : answered;
}

function formAfter(state: GenerateState, generation: number, reply: unknown): GenerateState {
  if (isStop(reply)) return refused(state, reply.stop);
  const form = reply as { given: unknown; inputs: FormInput[]; plan_inputs: Record<string, string> };
  if (state.unsent.length > 0) return { ...state, given: form.given, latest: { inputs: form.inputs, planInputs: form.plan_inputs, generation } };
  return { ...state, given: form.given, inputs: form.inputs, planInputs: form.plan_inputs, formDrawn: generation, formStop: undefined, locked: [], latest: undefined };
}

// refused is the state once the server stopped on a form call: its sentence is shown, and the
// last good form is drawn (the last reply taken, drawn or not). The edit that was refused is
// the one out; the edits waiting behind it stay and go next, with the `given` of that last good
// reply (a refused edit changed nothing). An edit on a locked input never waits, so none of
// them was made against the rows the refused edit would have shifted. What still waits locks as
// it did when it was taken: an input with a Remove waiting stays inert until that is drawn.
function refused(state: GenerateState, sentence: string): GenerateState {
  const good = state.latest;
  const drawnForm = { ...state, locked: [], ...(good ? { inputs: good.inputs } : {}) };
  return {
    ...drawnForm, formStop: sentence, applyWanted: false, latest: undefined,
    locked: state.unsent.reduce((locked, edit) => lockedBy({ ...drawnForm, locked }, edit), [] as string[]),
    ...(good ? { planInputs: good.planInputs, formDrawn: good.generation } : {}),
  };
}

function isStop(reply: unknown): reply is { stop: string } {
  return typeof reply === 'object' && reply !== null && typeof (reply as { stop?: unknown }).stop === 'string';
}

// viewModel is what the page draws: the list while no generator is picked, else the form, the
// plan and the focused input's help (`Problem: …` when it has one).
export function viewModel(state: GenerateState): ViewModel {
  const picked = state.picked;
  if (!picked) return { generators: narrowed(state.generators, state.filter), filter: state.filter, form: [], help: '' };
  const form = state.inputs.map(input => inputView(state, input));
  return {
    filter: state.filter,
    generator: { id: picked, name: state.generators.find(each => each.id === picked)?.name ?? picked },
    form, stop: state.formStop, plan: planView(state.plan), focus: state.focus, focusCell: state.focusCell,
    help: helpText(state.inputs.find(input => input.name === state.focus)),
  };
}

// narrowed is the generators whose id, name or summary holds the filter, in any case.
function narrowed(generators: GeneratorEntry[], filter: string): GeneratorEntry[] {
  const wanted = filter.trim().toLowerCase();
  return generators.filter(each => [each.id, each.name, each.summary].some(text => text.toLowerCase().includes(wanted)));
}

// inputView draws an input as what its control is: a menu (a text box while its `new…` is
// typed), a list's rows, tick boxes or tables; any other input is a text box.
function inputView(state: GenerateState, input: FormInput): InputView {
  const menu = input.control === 'menu' && state.typingNew !== input.name;
  return {
    name: input.name, label: input.label, control: controlOf(input, menu), value: input.value,
    hints: hintsOf(input, state.edited.includes(input.name)),
    problem: input.problem ?? input.not_read ?? undefined,
    choices: menu ? choicesOf(input) : undefined,
    read: input.read && input.read.lines.length > 0 ? input.read.lines : undefined,
    edit: { input: input.name },
    ...(state.locked.includes(input.name) ? { locked: true as const } : {}),
    ...manyOf(input),
  };
}

function controlOf(input: FormInput, menu: boolean): InputView['control'] {
  if (input.control === 'rows' || input.control === 'picks' || input.control === 'tables') return input.control;
  return menu ? 'menu' : 'text';
}

// manyOf is the parts of a list, tick boxes or tables input, for the control to draw.
function manyOf(input: FormInput): Pick<InputView, 'rows' | 'picks' | 'tables'> {
  if (input.control === 'rows') return { rows: rowsView(input.name, input.parts ?? [], input.flags ?? [], (input.items ?? []) as FormItem[]) };
  if (input.control === 'picks') return { picks: picksView(input.name, (input.items ?? []) as FormPick[], input.value) };
  if (input.control === 'tables') return { tables: tablesView(input.name, input.record, input.tables) };
  return {};
}

// hintsOf is the grey words after an input, as Neovim draws them: `(empty)`, `new · will be
// created`, the note (`from the record`) and `follows model` until the person edits it.
function hintsOf(input: FormInput, edited: boolean): string[] {
  const uses = input.default_uses ?? [];
  return [
    ...(input.value === '' && input.control !== 'tables' ? ['(empty)'] : []),
    ...(input.new ? ['new · will be created'] : []),
    ...(input.note && !edited ? [input.note] : []),
    ...(uses.length > 0 && !edited ? [`follows ${uses.join(', ')}`] : []),
  ];
}

// choicesOf is a menu's options: `(none)` first when the input is optional (else an empty
// `choose…` while it has no value), the choices with their labels, the value when it is none
// of them (a new name), and `new…` last when it takes a new name.
// Example: an optional menu of accounts with the new value projects lists (none), accounts,
// projects, new….
function choicesOf(input: FormInput): ChoiceView[] {
  const choices = input.choices ?? [];
  const option = (value: string, text: string): ChoiceView => ({ value, text, selected: value === input.value });
  const empty = input.optional ? [option('', '(none)')] : input.value === '' ? [option('', 'choose…')] : [];
  const unlisted = input.value !== '' && !choices.some(choice => choice.value === input.value) ? [option(input.value, input.value)] : [];
  const fresh: ChoiceView[] = input.allow_new ? [{ value: '', text: 'new…', selected: false, typeNew: true }] : [];
  return [...empty, ...choices.map(choice => option(choice.value, choice.label || choice.value)), ...unlisted, ...fresh];
}

// helpText is the line under the form: the focused input's problem, else how to write a list
// (`format`), else its help.
function helpText(input: FormInput | undefined): string {
  if (!input) return '';
  const problem = input.problem ?? input.not_read;
  if (problem) return `Problem: ${problem}`;
  return input.format ?? input.help;
}

// planView is the plan beside the form, worded as the plan preview words it (fileItems).
// Example: `+ src/a.py (31 lines)`, `~ src/b.py (+3 −1)`, then `1 hole to fill`.
function planView(plan: GenerateState['plan']): PlanView | undefined {
  if (!plan) return undefined;
  if ('stop' in plan) return { stop: plan.stop };
  const holes = plan.holes.filter(hole => hole.source === 'placeholder').length;
  return {
    files: fileItems(plan).map(item => ({ line: `${item.label} (${item.description})`, path: item.path })),
    holes: `${holes} ${holes === 1 ? 'hole' : 'holes'} to fill`,
    notes: plan.notes ?? [],
  };
}

// pageEventOf is the page's message as an event, or undefined when it is not one of the shapes
// above: the page is not trusted to send anything else.
// Example: { pick: 'crud' } is a pick; { pick: 3 } and { run: 'x' } are undefined.
export function pageEventOf(message: unknown): PageEvent | undefined {
  if (typeof message !== 'object' || message === null) return undefined;
  const entries = Object.entries(message);
  if (entries.length !== 1) return undefined;
  const [[key, value]] = entries;
  if (TEXT_EVENTS.includes(key)) return typeof value === 'string' ? { [key]: value } as PageEvent : undefined;
  if (FLAG_EVENTS.includes(key)) return value === true ? { [key]: true } as PageEvent : undefined;
  if (key === 'edit') {
    const edit = pageEditOf(value);
    return edit ? { edit } : undefined;
  }
  return undefined;
}

const TEXT_EVENTS = ['pick', 'filter', 'focus', 'cell', 'typeNew', 'showFile'];
const FLAG_EVENTS = ['apply', 'close', 'change'];

// windowOrPrompts says how Spellbook: New asks: in the window when the server answers
// `spellbook.formEdit` (its handshake lists the command) and the setting
// `sorcerer.spellbook.window` is on; else one question at a time, as before the window.
export function windowOrPrompts(commands: readonly string[] | undefined, windowSetting: boolean): 'window' | 'prompts' {
  return windowSetting && (commands ?? []).includes('spellbook.formEdit') ? 'window' : 'prompts';
}
