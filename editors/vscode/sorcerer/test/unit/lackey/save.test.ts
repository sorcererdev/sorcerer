import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { parseSave, saveListed, type Savable } from '../../../src/lackey/save';

test('save_is_read_as_its_list_of_uris', () => {
  assert.deepEqual(parseSave({ uris: ['file:///p/a.py', 'file:///p/b.py'] }), ['file:///p/a.py', 'file:///p/b.py']);
  assert.deepEqual(parseSave({ uris: ['file:///p/a.py', 3] }), ['file:///p/a.py']);
  assert.deepEqual(parseSave({}), []);
  assert.deepEqual(parseSave(undefined), []);
});

test('sorcerer_save_saves_each_listed_document_and_nothing_else', async () => {
  const saved: string[] = [];
  const document = (uri: string): Savable => ({
    uri: { toString: () => uri },
    save: async () => {
      saved.push(uri);
      return true;
    },
  });
  const open = [document('file:///p/a.py'), document('file:///p/b.py'), document('file:///p/other.py')];
  const count = await saveListed(['file:///p/a.py', 'file:///p/b.py', 'file:///p/closed.py'], open, uri => uri);
  assert.equal(count, 2);
  assert.deepEqual(saved.sort(), ['file:///p/a.py', 'file:///p/b.py']);
});
