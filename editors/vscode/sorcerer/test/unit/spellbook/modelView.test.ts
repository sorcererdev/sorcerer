import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { modelDocument } from '../../../src/spellbook/modelView';

test('the_lines_then_the_problems_with_their_line_numbers', () => {
  const reply = {
    aggregate: { name: 'Workout' },
    lines: ['Root        Workout   src/workout.rs', '  entries   Vec<Entry>'],
    problems: ['Workout.entries: write Vec<Entry>: an empty list already says there are none', 'Entry: Entry has no from_parts'],
  };
  assert.deepEqual(modelDocument(reply), {
    title: 'what spellbook read in Workout',
    text: [
      'Root        Workout   src/workout.rs',
      '  entries   Vec<Entry>',
      '',
      'problems:',
      '  Workout.entries: write Vec<Entry>: an empty list already says there are none',
      '  Entry: Entry has no from_parts',
    ].join('\n'),
    problemLines: [4, 5],
  });
});

test('no_problems_is_the_lines_alone', () => {
  assert.deepEqual(modelDocument({ aggregate: { name: 'Plan' }, lines: ['a'], problems: [] }),
    { title: 'what spellbook read in Plan', text: 'a', problemLines: [] });
});

test('not_an_aggregate_says_so', () => {
  assert.deepEqual(modelDocument({ not_aggregate: 'it holds two roots', path: 'src/plan.rs' }), { say: 'src/plan.rs: it holds two roots' });
});

test('a_stop_is_its_sentence_and_a_reply_nobody_knows_is_said', () => {
  assert.deepEqual(modelDocument({ stop: 'no aggregate is named "Nope"' }), { say: 'no aggregate is named "Nope"' });
  assert.deepEqual(modelDocument(undefined), { say: 'spellbook: the server answered something this version does not read' });
});
