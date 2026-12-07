import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  afterReply, callFor, type FormInput, type GenerateState, nextCall, onPanelClosed, openOn, pageEventOf, planCall, planDue, plansNoLongerShown, startState, viewModel, windowOrPrompts,
} from '../../../src/spellbook/generateModel';
import type { PageEdit } from '../../../src/spellbook/generateEdits';
import type { Plan } from '../../../src/spellbook/plan';
import { fixtureView } from './windowFixtures';

const GENERATORS = [
  { id: 'command', name: 'Command', summary: 'A command of a service' },
  { id: 'query', name: 'Query', summary: 'A query of a service' },
];
const HERE = 'src/bistro/booking/commands/create_booking.py';

function text(name: string, more: Partial<FormInput> = {}): FormInput {
  return { name, label: name[0].toUpperCase() + name.slice(1), help: `The ${name}`, control: 'text', value: '', default_uses: [], optional: false, problem: null, ...more };
}

const GIVEN_0 = { version: 1, values: {} };
const GIVEN_1 = { version: 1, values: { model: 'task' } };

// the form reply of `spellbook.form` or `spellbook.formEdit`
function formReply(given: unknown, inputs: FormInput[], planInputs: Record<string, string> = {}): unknown {
  return { given, inputs, plan_inputs: planInputs };
}

const PLAN: Plan = {
  id: 'p1', generator: 'command',
  files: [
    { path: 'src/a.py', status: 'new', text: 'x\n', lines: 31 },
    { path: 'src/b.py', status: 'changed', text: 'y\n', lines: 4, added: 3, removed: 1 },
  ],
  holes: [{ name: 'h', kind: 'k', instruction: 'i', source: 'placeholder', places: [] }],
};

// a state with `command` picked and its form drawn from GIVEN_0, nothing out
function drawn(inputs: FormInput[] = [text('model'), text('plural', { value: 'tasks', default_uses: ['model'] })]): GenerateState {
  const { state } = callFor(startState(GENERATORS, []), { pick: 'command' }, HERE);
  return afterReply(state, state.generation, formReply(GIVEN_0, inputs, { plural: 'tasks' }));
}

test('picking_a_generator_asks_spellbook_form_with_here', () => {
  const { state, call } = callFor(startState(GENERATORS, []), { pick: 'command' }, HERE);
  assert.deepEqual(call, { command: 'spellbook.form', arguments: ['command', {}, HERE] });
  assert.equal(state.picked, 'command');
  assert.equal(viewModel(state).generators, undefined, 'the list is hidden once a generator is picked');
});

test('opening_on_a_generator_with_inputs_asks_the_form_with_them_and_counts_them_as_typed', () => {
  const { state, call } = openOn(startState(GENERATORS, []), 'command', { root: 'Workout' }, null);
  assert.deepEqual(call, { command: 'spellbook.form', arguments: ['command', { root: 'Workout' }, null] });
  assert.deepEqual(state.edited, ['root']);
});

test('an_edit_asks_form_edit_with_the_given_kept_opaque', () => {
  const state = drawn();
  const { call } = callFor(state, { edit: { input: 'model', text: 'task' } }, HERE);
  assert.equal(call?.command, 'spellbook.formEdit');
  const [generator, given, here, edit] = call!.arguments;
  assert.equal(generator, 'command');
  assert.ok(given === state.given, 'the given of the last reply is passed through as it came');
  assert.equal(here, HERE);
  assert.deepEqual(edit, { input: 'model', text: 'task' });
});

test('a_reply_overtaken_by_a_later_edit_is_dropped', () => {
  // the plan is asked, then an edit is sent before the plan answers
  const asked = planCall(drawn())!;
  const edited = callFor(asked.state, { edit: { input: 'model', text: 'task' } }, HERE).state;
  assert.equal(afterReply(edited, asked.state.generation, PLAN), edited, 'the older plan reply leaves the state as it was');
  // a form reply for a generator no longer picked is dropped the same way
  const first = callFor(drawn(), { edit: { input: 'model', text: 'task' } }, HERE).state;
  const changed = callFor(first, { pick: 'query' }, HERE).state;
  assert.equal(afterReply(changed, first.generation, formReply(GIVEN_1, [text('model', { value: 'task' })])), changed);
});

test('edits_made_while_a_form_reply_is_out_wait_for_its_given', () => {
  const out = callFor(drawn(), { edit: { input: 'model', text: 'task' } }, HERE).state;
  const typed = callFor(callFor(out, { edit: { input: 'plural', text: 'ta' } }, HERE).state, { edit: { input: 'plural', text: 'tas' } }, HERE);
  assert.equal(typed.call, undefined, 'nothing is sent while a form reply is out');
  assert.deepEqual(typed.state.unsent, [{ input: 'plural', text: 'tas' }], 'a later text of the same input replaces the earlier');
  // the reply's given is taken, its form is not drawn (the person has typed since), and the
  // waiting edit goes out with that given
  const replied = afterReply(typed.state, typed.state.generation, formReply(GIVEN_1, [text('model', { value: 'task' })]));
  assert.ok(replied.given === GIVEN_1);
  assert.deepEqual(replied.inputs, drawn().inputs);
  const next = nextCall(replied, HERE);
  assert.deepEqual(next.call, { command: 'spellbook.formEdit', arguments: ['command', GIVEN_1, HERE, { input: 'plural', text: 'tas' }] });
  assert.deepEqual(next.state.unsent, []);
});

test('the_plan_is_asked_with_plan_inputs_only', () => {
  const state = drawn();
  assert.equal(planDue(state), true);
  const { call } = planCall(state)!;
  assert.deepEqual(call, { command: 'spellbook.plan', arguments: ['command', { plural: 'tasks' }] });
});

test('apply_asks_spellbook_apply_with_the_plan_id', () => {
  const asked = planCall(drawn())!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  assert.equal(planDue(planned), false);
  assert.deepEqual(callFor(planned, { apply: true }, HERE).call, { command: 'spellbook.apply', arguments: ['p1'] });
  // the status view's window leaves the first hole's file closed
  const status = { ...planned, openFirstHole: false as const };
  assert.deepEqual(callFor(status, { apply: true }, HERE).call, { command: 'spellbook.apply', arguments: ['p1', { open_first_hole: false }] });
});

test('apply_before_the_plan_of_the_last_edit_waits_for_it_and_a_later_edit_drops_it', () => {
  const edited = callFor(drawn(), { edit: { input: 'model', text: 'task' } }, HERE).state;
  const waiting = callFor(edited, { apply: true }, HERE);
  assert.equal(waiting.call, undefined);
  const replied = afterReply(waiting.state, waiting.state.generation, formReply(GIVEN_1, [text('model', { value: 'task' })]));
  const asked = planCall(replied)!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  assert.deepEqual(nextCall(planned, HERE).call, { command: 'spellbook.apply', arguments: ['p1'] });
  // an edit made while the apply waits drops it: nothing is applied the person has not seen
  const again = callFor(waiting.state, { edit: { input: 'model', text: 'tasks' } }, HERE).state;
  assert.equal(again.applyWanted, false);
});

test('a_plan_that_stops_shows_its_sentence_and_apply_applies_nothing_and_asks_again', () => {
  const asked = planCall(drawn())!;
  const stopped = afterReply(asked.state, asked.state.generation, { stop: 'Model is missing' });
  assert.deepEqual(viewModel(stopped).plan, { stop: 'Model is missing' });
  assert.equal(planDue(stopped), false);
  const again = callFor(stopped, { apply: true }, HERE);
  assert.equal(again.call, undefined, 'nothing is applied');
  assert.equal(viewModel(again.state).plan, undefined, 'the stop is forgotten');
  assert.deepEqual(planCall(again.state)?.call, { command: 'spellbook.plan', arguments: ['command', { plural: 'tasks' }] });
});

test('apply_on_a_plan_that_stopped_forgets_it_and_the_plan_is_due_again', () => {
  // the plan is shown, and the apply stops: the server no longer keeps the plan
  const asked = planCall(drawn())!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  const applying = callFor(planned, { apply: true }, HERE).state;
  const gone = afterReply(applying, applying.generation, { stop: 'that plan is gone (plans last ten minutes); make it again' });
  assert.deepEqual(viewModel(gone).plan, { stop: 'that plan is gone (plans last ten minutes); make it again' });
  assert.equal(planDue(gone), false);
  // Apply again asks for the plan, and applies nothing until the new plan is shown
  const again = callFor(gone, { apply: true }, HERE);
  assert.equal(again.call, undefined);
  assert.equal(again.state.plan, undefined);
  assert.equal(planDue(again.state), true);
  const replanned = planCall(again.state)!;
  assert.equal(replanned.call.command, 'spellbook.plan');
  const shown = afterReply(replanned.state, replanned.state.generation, { ...PLAN, id: 'p2' });
  assert.equal(nextCall(shown, HERE).call, undefined, 'the new plan is shown, not applied');
  assert.deepEqual(callFor(shown, { apply: true }, HERE).call, { command: 'spellbook.apply', arguments: ['p2'] });
});

test('apply_pressed_before_a_plan_that_stops_shows_the_stop', () => {
  // ctrl+s inside the plan's wait: the Apply waits, and the plan then stops
  const waiting = callFor(drawn(), { apply: true }, HERE).state;
  assert.equal(waiting.applyWanted, true);
  const asked = planCall(waiting)!;
  const stopped = afterReply(asked.state, asked.state.generation, { stop: 'a file there already' });
  const next = nextCall(stopped, HERE);
  assert.equal(next.call, undefined);
  assert.deepEqual(viewModel(next.state).plan, { stop: 'a file there already' }, 'the sentence stays, with Make the plan again');
  assert.equal(next.state.applyWanted, false);
  assert.equal(planDue(next.state), false);
});

test('apply_pressed_again_before_a_plan_made_again_that_stops_shows_the_stop', () => {
  // the plan expired at apply time; Apply asks it again and is pressed once more before it comes
  const asked = planCall(drawn())!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  const applying = callFor(planned, { apply: true }, HERE).state;
  const gone = afterReply(applying, applying.generation, { stop: 'that plan is gone (plans last ten minutes); make it again' });
  const again = callFor(gone, { apply: true }, HERE).state;
  const replanning = planCall(again)!;
  const waiting = callFor(replanning.state, { apply: true }, HERE).state;
  assert.equal(waiting.applyWanted, true);
  const stopped = afterReply(waiting, waiting.generation, { stop: 'a file changed since' });
  const next = nextCall(stopped, HERE);
  assert.equal(next.call, undefined);
  assert.deepEqual(viewModel(next.state).plan, { stop: 'a file changed since' });
  assert.equal(next.state.applyWanted, false);
});

test('closing_the_panel_while_an_apply_is_out_ends_the_window_with_the_apply', () => {
  const asked = planCall(drawn())!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  assert.equal(onPanelClosed(planned), 'end now');
  // the files are being written: what follows an apply (the hole session, the status, the
  // refused files) still runs once the reply comes
  const applying = callFor(planned, { apply: true }, HERE).state;
  assert.equal(onPanelClosed(applying), 'end with the apply');
});

test('the_previews_of_a_plan_made_again_are_no_longer_shown', () => {
  // a file of p1 was shown beside; a row is added and the plan is made again as p2
  const asked = planCall(drawn())!;
  const first = afterReply(asked.state, asked.state.generation, PLAN);
  assert.deepEqual(plansNoLongerShown(first, ['p1']), []);
  const edited = callFor(first, { edit: { input: 'model', text: 'task' } }, HERE).state;
  assert.deepEqual(plansNoLongerShown(edited, ['p1']), [], 'kept while the new plan is being made');
  const replied = afterReply(edited, edited.generation, formReply(GIVEN_1, [text('model', { value: 'task' })]));
  const again = planCall(replied)!;
  const second = afterReply(again.state, again.state.generation, { ...PLAN, id: 'p2' });
  assert.deepEqual(plansNoLongerShown(second, ['p1', 'p2']), ['p1']);
  // a plan that stopped shows no file
  const stopped = afterReply(again.state, again.state.generation, { stop: 'Model is missing' });
  assert.deepEqual(plansNoLongerShown(stopped, ['p1']), ['p1']);
});

test('the_plan_lists_each_file_as_the_plan_preview_words_it', () => {
  const asked = planCall(drawn())!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  assert.deepEqual(viewModel(planned).plan, {
    files: [{ line: '+ src/a.py (31 lines)', path: 'src/a.py' }, { line: '~ src/b.py (+3 −1)', path: 'src/b.py' }],
    holes: '1 hole to fill',
    notes: [],
  });
});

test('follows_model_is_shown_as_hint_until_typed_over', () => {
  const state = drawn();
  assert.deepEqual(viewModel(state).form.find(input => input.name === 'plural')?.hints, ['follows model']);
  const typed = callFor(state, { edit: { input: 'plural', text: 'taskses' } }, HERE).state;
  assert.deepEqual(viewModel(typed).form.find(input => input.name === 'plural')?.hints, []);
  // an empty value says so
  assert.deepEqual(viewModel(state).form.find(input => input.name === 'model')?.hints, ['(empty)']);
});

test('a_menu_with_allow_new_offers_new_and_marks_new_values', () => {
  const feature = text('feature', {
    control: 'menu', value: 'projects', optional: true, allow_new: true, new: true,
    choices: [{ value: 'accounts' }, { value: 'billing', label: 'billing · Billing' }],
  });
  const [input] = viewModel(drawn([feature])).form;
  assert.equal(input.control, 'menu');
  assert.deepEqual(input.choices, [
    { value: '', text: '(none)', selected: false },
    { value: 'accounts', text: 'accounts', selected: false },
    { value: 'billing', text: 'billing · Billing', selected: false },
    { value: 'projects', text: 'projects', selected: true },
    { value: '', text: 'new…', selected: false, typeNew: true },
  ]);
  assert.deepEqual(input.hints, ['new · will be created']);
  // picking `new…` turns the menu into a text box until the focus leaves it
  const typing = callFor(drawn([feature]), { typeNew: 'feature' }, HERE).state;
  assert.equal(viewModel(typing).form[0].control, 'text');
  assert.equal(viewModel(callFor(typing, { focus: 'other' }, HERE).state).form[0].control, 'menu');
});

test('a_root_menu_shows_read_lines_dimmed_and_not_read_as_problem', () => {
  const root = text('root', {
    control: 'menu', value: 'Workout', choices: [{ value: 'Workout', label: 'workouts · Workout' }],
    read: { lines: ['Root        Workout', '  fields    performed_on: Date'], problems: [] },
  });
  const missing = text('root', { control: 'menu', value: 'Gone', choices: [], not_read: 'No aggregate is named Gone.' });
  assert.deepEqual(viewModel(drawn([root])).form[0].read, ['Root        Workout', '  fields    performed_on: Date']);
  const view = viewModel(callFor(drawn([missing]), { focus: 'root' }, HERE).state);
  assert.equal(view.form[0].problem, 'No aggregate is named Gone.');
  assert.equal(view.help, 'Problem: No aggregate is named Gone.');
});

test('a_rows_picks_or_tables_input_is_its_control_with_format_as_help', () => {
  const fields = text('fields', { control: 'rows', value: 'title:text', format: 'Write each as name:kind[?], separated by commas.' });
  const methods = text('methods', { control: 'picks', value: 'add_entry' });
  const tables = text('tables', { control: 'tables', value: 'Workout=workouts' });
  const state = drawn([fields, methods, tables]);
  const view = viewModel(state);
  assert.deepEqual(view.form.map(input => [input.control, input.value]), [['rows', 'title:text'], ['picks', 'add_entry'], ['tables', 'Workout=workouts']]);
  assert.equal(viewModel(callFor(state, { focus: 'fields' }, HERE).state).help, 'Write each as name:kind[?], separated by commas.');
  assert.equal(viewModel(callFor(state, { focus: 'methods' }, HERE).state).help, 'The methods');
});

test('the_generators_come_recent_first_and_narrow_with_the_filter', () => {
  const state = startState(GENERATORS, ['query']);
  assert.deepEqual(viewModel(state).generators?.map(g => g.id), ['query', 'command']);
  const narrowed = callFor(state, { filter: 'COMM' }, HERE).state;
  assert.deepEqual(viewModel(narrowed).generators?.map(g => g.id), ['command']);
});

test('a_form_stop_is_shown_and_no_plan_is_asked', () => {
  const sent = callFor(drawn(), { edit: { input: 'model', text: 'task' } }, HERE).state;
  const stopped = afterReply(sent, sent.generation, { stop: 'Open the form again: it was made by another spellbook.' });
  assert.equal(viewModel(stopped).stop, 'Open the form again: it was made by another spellbook.');
  assert.equal(planDue(stopped), false);
});

test('only_the_page_events_the_window_knows_are_taken', () => {
  assert.deepEqual(pageEventOf({ edit: { input: 'model', text: 'task' } }), { edit: { input: 'model', text: 'task' } });
  assert.deepEqual(pageEventOf({ pick: 'command' }), { pick: 'command' });
  assert.deepEqual(pageEventOf({ apply: true }), { apply: true });
  for (const wrong of [null, 'apply', { edit: { input: 'model' } }, { edit: { input: 1, text: '' } }, { pick: 3 }, { apply: false }, { run: 'rm' }, { focus: 'a', pick: 'b' }]) {
    assert.equal(pageEventOf(wrong), undefined, JSON.stringify(wrong));
  }
});

test('windowOrPrompts_is_prompts_without_form_edit_or_with_the_setting_off', () => {
  const commands = ['spellbook.form', 'spellbook.formEdit', 'spellbook.plan'];
  assert.equal(windowOrPrompts(commands, true), 'window');
  assert.equal(windowOrPrompts(commands, false), 'prompts');
  assert.equal(windowOrPrompts(['spellbook.form', 'spellbook.plan'], true), 'prompts', 'a spellbook older than formEdit');
  assert.equal(windowOrPrompts(undefined, true), 'prompts');
});

test('a_focus_already_held_gives_the_same_state_back', () => {
  const state = callFor(drawn(), { focus: 'model' }, HERE).state;
  assert.equal(callFor(state, { focus: 'model' }, HERE).state, state, 'nothing changed: the panel draws nothing');
  assert.notEqual(callFor(state, { focus: 'plural' }, HERE).state, state);
});

test('after_a_form_stop_apply_does_not_apply_an_older_plan', () => {
  // the plan of the form drawn is shown; an edit then stops (an edit the server refused)
  const asked = planCall(drawn())!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  const sent = callFor(planned, { edit: { input: 'model', text: 'task' } }, HERE).state;
  const stopped = afterReply(sent, sent.generation, { stop: 'Fields has no row 3: it has 2.' });
  assert.equal(callFor(stopped, { apply: true }, HERE).call, undefined);
  // a plan asked, then overtaken and dropped, does not count as the plan of the form drawn
  const overtaken = planCall(afterReply(callFor(drawn(), { edit: { input: 'model', text: 'task' } }, HERE).state, 2, formReply(GIVEN_1, [text('model', { value: 'task' })])))!;
  const next = callFor(overtaken.state, { edit: { input: 'model', text: 'tasks' } }, HERE).state;
  const refused = afterReply(afterReply(next, overtaken.state.generation, PLAN), next.generation, { stop: 'Model is wrong' });
  assert.equal(refused.plan, undefined);
  assert.equal(callFor(refused, { apply: true }, HERE).call, undefined);
});

test('while_an_apply_is_out_only_the_filter_and_the_focus_are_taken', () => {
  const asked = planCall(drawn())!;
  const planned = afterReply(asked.state, asked.state.generation, PLAN);
  const applying = callFor(planned, { apply: true }, HERE).state;
  assert.equal(applying.asked, 'apply');
  for (const event of [{ pick: 'query' }, { change: true as const }, { edit: { input: 'model', text: 'x' } }, { typeNew: 'model' }, { apply: true as const }]) {
    const after = callFor(applying, event, HERE);
    assert.equal(after.state, applying, JSON.stringify(event));
    assert.equal(after.call, undefined, JSON.stringify(event));
  }
  assert.equal(callFor(applying, { focus: 'plural' }, HERE).state.focus, 'plural');
});

// ---- rows, tick boxes and tables ----

function sentFor(edit: PageEdit): unknown {
  return callFor(drawn(), { edit }, HERE).call?.arguments.at(-1);
}

test('row_flag_pick_and_table_edits_are_sent_to_form_edit_in_the_servers_shapes', () => {
  assert.deepEqual(sentFor({ input: 'fields', row: 1, part: 'kind', text: 'int' }), { input: 'fields', row: 1, part: 'kind', text: 'int' });
  assert.deepEqual(sentFor({ input: 'fields', row: 0, flag: 'unique', on: true }), { input: 'fields', row: 0, flag: 'unique', on: true });
  assert.deepEqual(sentFor({ input: 'fields', add_row: true }), { input: 'fields', add_row: true });
  assert.deepEqual(sentFor({ input: 'fields', remove_row: 2 }), { input: 'fields', remove_row: 2 });
  assert.deepEqual(sentFor({ input: 'methods', pick: 0, on: false }), { input: 'methods', pick: 0, on: false });
  assert.deepEqual(sentFor({ input: 'tables', put_back: 'Workout.entries' }), { input: 'tables', put_back: 'Workout.entries' });
  // the page's text of a rename is the new name, and of a judgement its value
  assert.deepEqual(sentFor({ input: 'tables', rename: { address: 'Workout.entries' }, text: 'logs' }), { input: 'tables', rename: { address: 'Workout.entries', name: 'logs' } });
  assert.deepEqual(sentFor({ input: 'tables', judge: { address: 'Workout.entries.sets.weight' }, text: 'table' }), { input: 'tables', judge: { address: 'Workout.entries.sets.weight', value: 'table' } });
});

test('edits_waiting_for_a_form_reply_keep_their_order_and_replace_only_the_cell_being_typed_in', () => {
  const out = callFor(drawn(), { edit: { input: 'model', text: 'task' } }, HERE).state;
  const cell = (text: string): PageEdit => ({ input: 'fields', row: 2, part: 'name', text });
  const typed = ['t', 'ti'].reduce((state, text) => callFor(state, { edit: cell(text) }, HERE).state, out);
  assert.deepEqual(typed.unsent, [cell('ti')], 'typing in one cell keeps the last text');
  const removed = callFor(typed, { edit: { input: 'fields', remove_row: 0 } }, HERE).state;
  const again = callFor(removed, { edit: cell('tit') }, HERE).state;
  assert.deepEqual(again.unsent, [cell('ti'), { input: 'fields', remove_row: 0 }], 'a cell edit after the remove is not taken: its row number is stale');
  const ticked = callFor(callFor(out, { edit: { input: 'fields', row: 0, flag: 'unique', on: true } }, HERE).state, { edit: { input: 'fields', row: 0, flag: 'unique', on: false } }, HERE).state;
  assert.deepEqual(ticked.unsent, [{ input: 'fields', row: 0, flag: 'unique', on: false }]);
  const added = callFor(callFor(out, { edit: { input: 'fields', add_row: true } }, HERE).state, { edit: { input: 'fields', add_row: true } }, HERE).state;
  assert.equal(added.unsent.length, 1, 'the second click on Add a row waits for the first to be drawn');
});

test('pageEventOf_takes_the_row_pick_and_table_edits_and_nothing_else', () => {
  const edits: unknown[] = [
    { input: 'fields', row: 0, part: 'name', text: 'a' }, { input: 'fields', row: 0, flag: 'unique', on: true }, { input: 'fields', add_row: true },
    { input: 'fields', remove_row: 1 }, { input: 'methods', pick: 2, on: true }, { input: 'tables', rename: { address: 'W' }, text: 'x' },
    { input: 'tables', put_back: 'W' }, { input: 'tables', judge: { address: 'W.a' }, text: 'table' },
  ];
  for (const edit of edits) assert.deepEqual(pageEventOf({ edit }), { edit }, JSON.stringify(edit));
  const wrong: unknown[] = [
    { input: 'fields', row: '0', part: 'name', text: 'a' }, { input: 'fields', row: -1, flag: 'unique', on: true }, { input: 'fields', row: 1.5, flag: 'u', on: true },
    { input: 'fields', add_row: false }, { input: 'fields', remove_row: 1, text: 'x' }, { input: 'methods', pick: 0 }, { input: 'tables', rename: { address: 'W' } },
    { input: 'tables', rename: { address: 3 }, text: 'x' }, { input: 'tables', rename: { address: 'W', more: 1 }, text: 'x' }, { input: 'tables', put_back: 3 },
    { input: 'fields', row: 0, part: 'name', text: 'a', extra: 1 }, { text: 'x' },
  ];
  for (const edit of wrong) assert.equal(pageEventOf({ edit }), undefined, JSON.stringify(edit));
});

test('a_list_tick_boxes_and_tables_input_each_become_their_control_in_the_view', () => {
  const kinds = (name: string) => fixtureView(name).form.map(input => input.control);
  assert.deepEqual(kinds('spellbook_rows/plain'), ['text', 'rows']);
  assert.deepEqual(kinds('spellbook_picks/new'), ['menu', 'picks']);
  assert.deepEqual(kinds('spellbook_tables/plain'), ['menu', 'tables']);
  const tables = fixtureView('spellbook_tables/pick_table_rename').form[1];
  assert.deepEqual(tables.hints, [], 'a tables input is not `(empty)`');
  assert.deepEqual(tables.tables?.record, ['No record yet: .sorcerer/spellbook/records/workouts.workout.toml']);
  assert.equal(tables.tables?.tables[3].putBack?.hasOwnProperty('put_back'), true);
  assert.equal(tables.tables?.tables[0].putBack, undefined);
});

// ---- a table is locked while an edit that shifts its rows is out ----

const FIELDS = (): FormInput[] => [text('model'), text('fields', { control: 'rows', value: 'a:text,b:text,c:text' })];
const REMOVE: PageEdit = { input: 'fields', remove_row: 0 };

test('a_double_click_on_remove_sends_one_edit_and_the_table_is_drawn_locked', () => {
  const first = callFor(drawn(FIELDS()), { edit: REMOVE }, HERE);
  assert.ok(first.call);
  assert.deepEqual(viewModel(first.state).form.map(input => input.locked === true), [false, true], 'the table is inert while the edit is out');
  const second = callFor(first.state, { edit: REMOVE }, HERE);
  assert.equal(second.call, undefined);
  assert.deepEqual(second.state.unsent, [], 'the second click is not taken');
});

test('put_back_twice_sends_one_edit', () => {
  const back: PageEdit = { input: 'tables', put_back: 'Workout.entries' };
  const state = drawn([text('tables', { control: 'tables' })]);
  const first = callFor(state, { edit: back }, HERE);
  assert.ok(first.call);
  const second = callFor(first.state, { edit: back }, HERE);
  assert.deepEqual([second.call, second.state.unsent], [undefined, []]);
});

test('typing_in_a_cell_during_a_remove_is_not_taken_but_other_inputs_still_queue', () => {
  const out = callFor(drawn(FIELDS()), { edit: REMOVE }, HERE).state;
  const cell = callFor(out, { edit: { input: 'fields', row: 2, part: 'name', text: 'x' } }, HERE).state;
  assert.deepEqual(cell.unsent, []);
  const model = callFor(out, { edit: { input: 'model', text: 'task' } }, HERE).state;
  assert.deepEqual(model.unsent, [{ input: 'model', text: 'task' }]);
  assert.equal(viewModel(model).form[1].locked, true, 'still locked until the form is drawn');
  const drawnAgain = afterReply(callFor(model, { edit: { input: 'model', text: 'task' } }, HERE).state, out.generation, formReply(GIVEN_1, FIELDS()));
  assert.equal(viewModel(drawnAgain).form[1].locked, true, 'a reply not drawn (edits wait) does not unlock');
});

test('a_cell_or_a_tick_made_before_a_remove_keeps_its_place_and_the_reply_unlocks_the_table', () => {
  const cell: PageEdit = { input: 'fields', row: 2, part: 'name', text: 'x' };
  const waiting = callFor(callFor({ ...drawn(FIELDS()), edited: ['fields'] }, { edit: { input: 'model', text: 'm' } }, HERE).state, { edit: cell }, HERE).state;
  const removed = callFor(waiting, { edit: REMOVE }, HERE).state;
  assert.deepEqual(removed.unsent, [cell, REMOVE], 'the cell edit was made on the form shown, so it goes first');
  const out = callFor(drawn(FIELDS()), { edit: REMOVE }, HERE);
  const unlocked = afterReply(out.state, out.state.generation, formReply(GIVEN_1, FIELDS()));
  assert.equal(viewModel(unlocked).form[1].locked, undefined);
});

test('a_refused_edit_redraws_the_last_good_form_and_keeps_the_edits_waiting_behind_it', () => {
  const picked = { ...drawn(FIELDS()), edited: ['fields'] };
  const first = callFor(picked, { edit: { input: 'model', text: 'a' } }, HERE);
  const queued = callFor(callFor(first.state, { edit: REMOVE }, HERE).state, { edit: { input: 'model', text: 'ab' } }, HERE).state;
  // the first reply is not drawn (edits wait): its form is the last good one
  const good = FIELDS().map(input => (input.name === 'model' ? { ...input, value: 'a' } : input));
  const afterFirst = afterReply(queued, queued.generation, formReply(GIVEN_1, good));
  assert.equal(afterFirst.asked, undefined);
  const sentRemove = nextCall(afterFirst, HERE);
  assert.deepEqual(sentRemove.call?.arguments.at(-1), REMOVE);
  // the server refuses the remove
  const refused = afterReply(sentRemove.state, sentRemove.state.generation, { stop: 'fields has no row 1' });
  assert.equal(refused.formStop, 'fields has no row 1');
  assert.equal(viewModel(refused).form[0].value, 'a', 'the last good form is drawn');
  assert.deepEqual(refused.unsent, [{ input: 'model', text: 'ab' }], 'the edit behind it is kept');
  assert.equal(viewModel(refused).form[1].locked, undefined);
  const next = nextCall(refused, HERE);
  assert.deepEqual(next.call?.arguments.slice(1, 2), [GIVEN_1], 'it is sent with the given of the last good reply');
  assert.deepEqual(next.call?.arguments.at(-1), { input: 'model', text: 'ab' });
});

test('a_picked_name_is_ticked_as_the_server_compares_names', () => {
  const picks = text('methods', { control: 'picks', value: 'AddEntry, log-set', items: [
    { name: 'add_entry', label: 'add_entry()', state: 'new' }, { name: 'log_set', label: 'log_set()', state: 'new' }, { name: 'logset', label: 'logset()', state: 'new' }] });
  assert.deepEqual(viewModel(drawn([picks])).form[0].picks?.map(pick => pick.checked), [true, true, false]);
});

test('the_cell_that_had_the_focus_is_kept_with_the_input', () => {
  const state = callFor(callFor(drawn(FIELDS()), { focus: 'fields' }, HERE).state, { cell: 'box:2:name' }, HERE).state;
  assert.equal(viewModel(state).focusCell, 'box:2:name');
  assert.equal(viewModel(callFor(state, { focus: 'model' }, HERE).state).focusCell, undefined, 'another input drops it');
  assert.equal(callFor(state, { cell: 'box:2:name' }, HERE).state, state);
  assert.deepEqual(pageEventOf({ cell: 'box:2:name' }), { cell: 'box:2:name' });
});

test('a_refused_edit_leaves_the_input_locked_while_a_remove_still_waits', () => {
  const cell: PageEdit = { input: 'fields', row: 0, part: 'name', text: 'a:' };
  const out = callFor(drawn(FIELDS()), { edit: cell }, HERE).state;
  const waiting = callFor(out, { edit: { input: 'fields', remove_row: 2 } }, HERE).state;
  const refused = afterReply(waiting, waiting.generation, { stop: 'a row cannot hold a colon' });
  assert.deepEqual(refused.unsent, [{ input: 'fields', remove_row: 2 }]);
  assert.equal(viewModel(refused).form[1].locked, true, 'the table stays inert until the remove is drawn');
  const sent = nextCall(refused, HERE).state;
  assert.equal(callFor(sent, { edit: { input: 'fields', remove_row: 2 } }, HERE).call, undefined, 'a second Remove is not taken');
});

test('a_text_edit_locks_every_tick_box_input_and_each_list_not_edited_yet', () => {
  const inputs = [text('model'), text('fields', { control: 'rows' }), text('methods', { control: 'picks' })];
  const out = callFor(drawn(inputs), { edit: { input: 'model', text: 'x' } }, HERE).state;
  assert.deepEqual(viewModel(out).form.map(input => input.locked === true), [false, true, true]);
  const edited = callFor({ ...drawn(inputs), edited: ['fields'] }, { edit: { input: 'model', text: 'x' } }, HERE).state;
  assert.deepEqual(viewModel(edited).form.map(input => input.locked === true), [false, false, true], 'a list the person has edited keeps its own rows');
});
