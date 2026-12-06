import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { checksTo, rootChoices, type StatusNode, type StatusReply, statusHeading, statusTree, stepKey } from '../../../src/spellbook/statusTree';

// the tests run from out/test/unit/spellbook: the fixtures are in the extension's test folder
const FIXTURES = join(__dirname, '..', '..', '..', '..', 'test', 'fixtures', 'status');

function fixture(name: string): StatusReply {
  return JSON.parse(readFileSync(join(FIXTURES, `${name}.json`), 'utf8')) as StatusReply;
}

const NOTHING_CHECKING: ReadonlySet<string> = new Set();
const NO_OUTPUT: ReadonlyMap<string, string[]> = new Map();

function rows(name: string, checking = NOTHING_CHECKING, outputs = NO_OUTPUT): StatusNode[] {
  return statusTree(fixture(name), checking, outputs);
}

test('the_first_rows_are_the_steps_in_order', () => {
  const steps = rows('workout');
  assert.deepEqual(steps.map(step => step.label), ['1 Domain model', '2 Persistence', '3 Use cases', '4 Routes and pages']);
  assert.deepEqual(steps.map(step => step.description), ['workout.rs · workout_test.rs', 'workout_repo.rs · workout_rows.rs', 'find_workout.rs · list_workouts.rs', '']);
  assert.deepEqual(steps.map(step => step.icon), ['done', 'done', 'half', 'todo']);
  assert.deepEqual(steps[2].step, { sequence: 'aggregate', number: 3 });
});

test('a_step_passes_back_what_the_server_says_enter_does', () => {
  const steps = rows('workout');
  assert.deepEqual(steps[2].enter, { form: { generator: 'usecases', given: { root: 'Workout' } } });
  assert.deepEqual(steps[0].enter, { say: 'Domain model is done and checked.' });
});

test('notes_and_waits_are_dimmed_children', () => {
  const [, , useCases, routes] = rows('workout');
  assert.deepEqual(useCases.children.filter(child => child.icon === 'note').map(child => [child.label, child.dimmed]), [['check not run', true]]);
  assert.deepEqual(routes.children.map(child => [child.label, child.icon, child.dimmed]), [['waits for step 3', 'note', true]]);
});

test('a_hole_child_opens_its_file_at_the_placeholder', () => {
  const holes = rows('workout')[2].children.filter(child => child.icon === 'hole');
  assert.deepEqual(holes.map(hole => hole.label), ['refuse_log_set  a.py:1', 'refuse_add_entry  b.py:1']);
  assert.deepEqual(holes[0].open, { file: 'src/a.py', line: 1, column: 5, endColumn: 6 });
  assert.equal(holes[0].dimmed, false);
  assert.equal(holes[0].step, undefined);
});

test('a_step_with_output_has_a_collapsed_failed_check_child_with_every_line', () => {
  const lines = Array.from({ length: 40 }, (_, i) => `line ${i + 1}`);
  const outputs = new Map([[stepKey('Workout', 'aggregate', 3), lines]]);
  const failed = rows('workout', NOTHING_CHECKING, outputs)[2].children.find(child => child.icon === 'checkFailed');
  assert.ok(failed);
  assert.equal(failed.label, 'check failed');
  assert.equal(failed.folded, 'collapsed');
  assert.deepEqual(failed.children.map(child => child.label), lines);
  assert.deepEqual(new Set(failed.children.map(child => child.icon)), new Set(['output']));
});

test('a_step_with_no_output_has_no_failed_check_child', () => {
  assert.equal(rows('workout')[2].children.some(child => child.icon === 'checkFailed'), false);
});

test('a_problem_is_the_first_row', () => {
  const reply = { ...fixture('workout'), problem: 'the record of Workout does not read' };
  const tree = statusTree(reply, NOTHING_CHECKING, NO_OUTPUT);
  assert.deepEqual([tree[0].label, tree[0].icon], ['the record of Workout does not read', 'problem']);
  assert.equal(tree.length, 5);
});

test('a_step_being_checked_shows_the_checking_icon', () => {
  const steps = rows('workout', new Set([stepKey('Workout', 'aggregate', 3)]));
  assert.deepEqual(steps.map(step => step.icon), ['done', 'done', 'checking', 'todo']);
});

test('an_empty_project_has_no_steps_and_the_row_says_the_servers_sentence', () => {
  const tree = rows('empty');
  assert.equal(tree.length, 1);
  assert.deepEqual([tree[0].label, tree[0].icon, tree[0].step], ['This project has no aggregate root yet: press n to write the first.', 'problem', undefined]);
});

test('a_finished_root_has_every_step_done', () => {
  assert.deepEqual(rows('done').map(step => step.icon), ['done', 'done', 'done', 'done']);
});

test('a_second_sequence_has_its_steps_under_its_own_row', () => {
  const tree = rows('routine');
  assert.deepEqual(tree.map(row => [row.label, row.icon, row.folded]), [['Aggregate', 'todo', 'expanded'], ['Billing', 'half', 'expanded']]);
  assert.deepEqual(tree[1].children.map(step => step.label), ['1 Invoice', '2 Reminders']);
  assert.deepEqual(tree[1].children[1].step, { sequence: 'billing', number: 2 });
});

test('the_heading_is_the_roots_label_and_the_headline', () => {
  assert.deepEqual(statusHeading(fixture('workout')), { title: 'workouts · Workout', description: '2 of 4 steps done' });
  assert.deepEqual(statusHeading(fixture('empty')), { title: '', description: 'This project has no aggregate root yet: press n to write the first.' });
});

test('ids_are_the_same_for_equal_replies_and_differ_between_rows', () => {
  const ids = (tree: StatusNode[]): string[] => tree.flatMap(row => [row.id, ...ids(row.children)]);
  const first = ids(rows('workout'));
  assert.deepEqual(ids(rows('workout')), first);
  assert.equal(new Set(first).size, first.length);
  const routine = ids(rows('routine'));
  assert.equal(new Set(routine).size, routine.length);
});

test('a_step_keeps_its_id_when_its_state_changes', () => {
  const [before] = rows('workout');
  const [after] = rows('workout', new Set([stepKey('Workout', 'aggregate', 1)]));
  assert.equal(after.id, before.id);
});

test('the_roots_to_switch_to_are_listed_with_their_progress', () => {
  assert.deepEqual(rootChoices(fixture('workout')), [
    { label: '◐ workouts · Workout', description: '2 of 4 · step 3: check not run', root: 'Workout' },
    { label: '◐ workouts · Routine', description: '0 of 4 · step 1: check not run', root: 'Routine' },
    { label: '✔ workouts · Exercise', description: 'done', root: 'Exercise' },
  ]);
});

test('two_roots_of_one_name_are_told_apart_by_their_feature', () => {
  const reply = fixture('workout');
  reply.roots.push({ name: 'Workout', feature: 'catalog', label: 'catalog · Workout', mark: '○', progress: '0 of 4', shown: false });
  const roots = rootChoices(reply).map(choice => choice.root);
  assert.deepEqual(roots, ['workouts::Workout', 'Routine', 'Exercise', 'catalog::Workout']);
});

test('checking_a_step_first_checks_each_earlier_step_that_is_stale', () => {
  const flow = fixture('workout').flows[0];
  flow.steps[0].check = { state: 'files changed', command: 'x' };
  flow.steps[1].check = { state: 'not run', command: 'x' };
  assert.deepEqual(checksTo(flow, 3), [1, 2, 3]);
  flow.steps[1].holes = [flow.steps[2].holes[0]];
  assert.deepEqual(checksTo(flow, 3), [1, 3]);
  flow.steps[1].holes = [];
  flow.steps[1].status = 'waits';
  assert.deepEqual(checksTo(flow, 3), [1, 3]);
});
