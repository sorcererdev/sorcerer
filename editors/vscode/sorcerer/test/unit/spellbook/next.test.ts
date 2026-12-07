import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { afterApplyFromCode, nextSupportOf, type PendingCheck, pendingOf, saveSettlesStep } from '../../../src/spellbook/next';
import type { Enter, StatusReply, StepShown } from '../../../src/spellbook/statusTree';

const PENDING: PendingCheck = { root: 'Workout', sequence: 'notes', step: 1, files: ['notes/workout.rs'] };
const HOLE = { name: 'remember', kind: 'text', file: 'notes/workout.rs', line: 2, column: 1, end_column: 9, text: 'remember' };

function step(number: number, over: Partial<StepShown> = {}): StepShown {
  return {
    number, name: `Step ${number}`, key: `s${number}`, generator: 'notes', status: 'todo', mark: '○', line: '', notes: [], holes: [],
    check: null, enter: { say: 'nothing' }, ...over,
  };
}

// a status whose `next` does `next`, with step 1 holding `holes`
function status(next: Enter | null, holes = [HOLE]): StatusReply {
  return {
    root: 'Workout', feature: 'workouts', label: 'workouts · Workout', headline: '', done: false, trusted: true, problem: null,
    flows: [{ id: 'notes', name: 'Notes', input: 'root', steps: [step(1, { holes, check: { state: 'not run', command: 'git --version' } }), step(2)] }],
    roots: [], next: next && { text: 'next', do: next },
  };
}

test('checks_once_when_the_remembered_step_is_next_to_check', () => {
  const now = status({ check: { sequence: 'notes', root: 'Workout', step: 1 } }, []);
  assert.deepEqual(afterApplyFromCode(PENDING, now), { run: { sequence: 'notes', root: 'Workout', step: 1 }, keep: undefined });
});

test('forgets_when_next_moved_on', () => {
  const form: Enter = { form: { generator: 'review', given: { root: 'Workout' } } };
  assert.deepEqual(afterApplyFromCode(PENDING, status(form, [])), { keep: undefined });
  assert.deepEqual(afterApplyFromCode(PENDING, status(null, [])), { keep: undefined });
  // the check of another step is not this step's
  const other = status({ check: { sequence: 'notes', root: 'Workout', step: 2 } }, []);
  assert.deepEqual(afterApplyFromCode(PENDING, other), { keep: undefined });
});

test('keeps_while_holes_are_open', () => {
  const hole: Enter = { hole: { path: 'notes/workout.rs', line: 2, column: 1 } };
  assert.deepEqual(afterApplyFromCode(PENDING, status(hole)), { keep: PENDING });
});

test('forgets_when_the_hole_belongs_to_another_step', () => {
  const elsewhere: Enter = { hole: { path: 'src/other.rs', line: 9, column: 1 } };
  assert.deepEqual(afterApplyFromCode(PENDING, status(elsewhere)), { keep: undefined });
});

test('nothing_remembered_runs_nothing', () => {
  const now = status({ check: { sequence: 'notes', root: 'Workout', step: 1 } }, []);
  assert.deepEqual(afterApplyFromCode(undefined, now), { keep: undefined });
});

test('the_step_a_form_starts_is_the_one_not_done_that_opens_it', () => {
  const form: Enter = { form: { generator: 'notes', given: { root: 'Workout' } } };
  const now = status(form);
  now.flows[0].steps[0].enter = form;
  now.flows[0].steps[1].generator = 'notes';
  assert.deepEqual(pendingOf(now, form), { ...PENDING, files: [] });
  now.flows[0].steps[0].status = 'done';
  assert.equal(pendingOf(now, form), undefined);
  assert.equal(pendingOf({ ...now, root: null }, form), undefined);
});

test('keeping_a_step_remembers_the_files_of_its_holes', () => {
  const hole: Enter = { hole: { path: 'notes/workout.rs', line: 2, column: 1 } };
  const started = { ...PENDING, files: [] };
  assert.deepEqual(afterApplyFromCode(started, status(hole)), { keep: PENDING });
});

test('an_unrelated_save_with_the_hole_filled_but_unsaved_asks_nothing_and_keeps_the_memory', () => {
  assert.equal(saveSettlesStep(PENDING, 'src/other.rs', ['notes/workout.rs']), false);
  assert.equal(saveSettlesStep(PENDING, 'src/other.rs', []), false);
});

test('the_save_of_a_hole_file_asks_unless_a_hole_file_is_still_unsaved', () => {
  assert.equal(saveSettlesStep(PENDING, 'notes/workout.rs', []), true);
  assert.equal(saveSettlesStep(PENDING, 'notes/workout.rs', ['src/other.rs']), true);
  const two = { ...PENDING, files: ['notes/a.rs', 'notes/b.rs'] };
  assert.equal(saveSettlesStep(two, 'notes/a.rs', ['notes/b.rs']), false);
});

test('a_server_still_starting_is_told_apart_from_an_older_one', () => {
  // before the handshake ends the client has no initialize result: that is not an older server
  assert.equal(nextSupportOf(undefined), 'starting');
  assert.equal(nextSupportOf({ capabilities: { executeCommandProvider: { commands: ['spellbook.status', 'spellbook.next'] } } }), 'knows next');
  assert.equal(nextSupportOf({ capabilities: { executeCommandProvider: { commands: ['spellbook.status'] } } }), 'older');
  assert.equal(nextSupportOf({ capabilities: {} }), 'older');
});
