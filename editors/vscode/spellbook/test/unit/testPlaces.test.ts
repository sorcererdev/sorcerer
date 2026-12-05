import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { placesAction } from '../../src/testPlaces';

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

test('a_missing_path_with_no_place_is_created', () => {
  assert.deepEqual(placesAction({ places: [], missing: '/w/tests/a.rs' }), { kind: 'create', path: '/w/tests/a.rs' });
  assert.deepEqual(placesAction({ missing: '/w/tests/a.rs' }), { kind: 'create', path: '/w/tests/a.rs' });
});

test('an_empty_answer_does_nothing', () => {
  assert.deepEqual(placesAction({}), { kind: 'nothing' });
});
