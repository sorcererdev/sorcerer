import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { nearestLine, placesOf, undoLastCommands, undoneText, withLanded } from '../../../src/shared/lastChange';

const at = (line: number) => ({ range: { start: { line } } });

test('an_edit_starts_at_the_first_changed_line_of_each_file_once', () => {
  const places = placesOf({
    changes: { 'file:///a.py': [at(4), at(2)] },
    documentChanges: [{ textDocument: { uri: 'file:///c.py' }, edits: [at(7)] }, { kind: 'create', uri: 'file:///b.py' }],
  });
  assert.deepEqual(places, [{ uri: 'file:///a.py', line: 2 }, { uri: 'file:///c.py', line: 7 }, { uri: 'file:///b.py', line: 0 }]);
  assert.deepEqual(placesOf(undefined), []);
});

test('the_nearest_mark_is_found', () => {
  assert.equal(nearestLine([3, 40], 10), 3);
  assert.equal(nearestLine([], 10), undefined);
});

test('the_undo_says_whose_change_and_where', () => {
  assert.equal(undoneText('conjure', 'a.py', 11), "undo: conjure's last change (a.py:12)");
});

test('each_tool_keeps_its_latest_change_and_the_latest_of_all_is_last', () => {
  const change = (tool: string, file: string) => ({ by: { tool }, file });
  const landed = [change('conjure', 'a.py'), change('spellbook', 'b.py'), change('conjure', 'c.py')]
    .reduce(withLanded, [] as { by: { tool: string }; file: string }[]);
  assert.deepEqual(landed, [change('spellbook', 'b.py'), change('conjure', 'c.py')]);
});

test('ctrl_m_u_takes_every_old_id_whose_old_extension_does_not_run', () => {
  const none = { scry: false, conjure: false, spellbook: false, lackey: false };
  assert.deepEqual(undoLastCommands(none), ['sorcerer.undoLast', 'conjure.keys.undoLast', 'spellbook.undoLast', 'lackey.keys.undoLast']);
  // a 0.16.x conjure still running registers conjure.keys.undoLast itself, before or after this one
  assert.deepEqual(undoLastCommands({ ...none, conjure: true }), ['sorcerer.undoLast', 'spellbook.undoLast', 'lackey.keys.undoLast']);
  // scry had no undo
  assert.deepEqual(undoLastCommands({ scry: true, conjure: true, spellbook: true, lackey: true }), ['sorcerer.undoLast']);
});
