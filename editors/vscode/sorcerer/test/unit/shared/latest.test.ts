import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { Latest } from '../../../src/shared/latest';

test('only_the_newest_ask_counts', () => {
  const latest = new Latest();
  const a = latest.ask();
  const b = latest.ask();
  assert.equal(latest.isNewest(a), false);
  assert.equal(latest.isNewest(b), true);
});

test('a_single_ask_is_the_newest_until_another_comes', () => {
  const latest = new Latest();
  const only = latest.ask();
  assert.equal(latest.isNewest(only), true);
  latest.ask();
  assert.equal(latest.isNewest(only), false);
});
