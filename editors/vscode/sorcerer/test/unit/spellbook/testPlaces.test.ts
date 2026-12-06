import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { placesAction } from '../../../src/spellbook/testPlaces';

const place = (label: string) => ({ uri: `file:///w/${label}`, line: 0, label });

test('a_stop_is_said', () => {
  assert.deepEqual(placesAction({ stop: 'no tests here' }), { kind: 'say', text: 'no tests here' });
});

test('several_places_are_picked_from', () => {
  const places = [place('a'), place('b')];
  assert.deepEqual(placesAction({ places }), { kind: 'pick', places });
});

test('one_place_is_left_to_the_server_which_opened_it', () => {
  assert.deepEqual(placesAction({ places: [place('a')] }), { kind: 'nothing' });
});

// The server sends `missing` as a file URI (as every place); it must stay one, not be read as
// a path (which named the new document `/file:///…`).
test('a_missing_uri_with_no_place_is_created_as_that_uri', () => {
  const missing = 'file:///w/tests/a_test.ext';
  assert.deepEqual(placesAction({ places: [], missing }), { kind: 'create', uri: missing });
  assert.deepEqual(placesAction({ missing }), { kind: 'create', uri: missing });
});

test('an_empty_answer_does_nothing', () => {
  assert.deepEqual(placesAction({}), { kind: 'nothing' });
});
