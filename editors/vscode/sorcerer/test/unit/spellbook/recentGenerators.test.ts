import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { recentFirst, remembered } from '../../../src/spellbook/recentGenerators';

const PACK = [{ id: 'command' }, { id: 'query' }, { id: 'crud' }, { id: 'model' }];

test('recent_ones_come_first_in_recent_order_then_pack_order', () => {
  assert.deepEqual(recentFirst(PACK, ['crud', 'gone', 'command']).map(g => g.id), ['crud', 'command', 'query', 'model']);
  assert.deepEqual(recentFirst(PACK, []).map(g => g.id), ['command', 'query', 'crud', 'model']);
});

test('remembered_moves_a_name_to_the_front_without_dropping_any', () => {
  const many = Array.from({ length: 40 }, (_, i) => `g${i}`);
  const after = remembered(many, 'g30');
  assert.equal(after[0], 'g30');
  assert.equal(after.length, 40, 'no cap: every name is kept');
  assert.deepEqual(remembered(['a', 'b'], 'c'), ['c', 'a', 'b']);
});
