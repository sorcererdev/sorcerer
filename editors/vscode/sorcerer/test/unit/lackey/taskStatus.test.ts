import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { parseTask, taskStatusText } from '../../../src/lackey/taskStatus';

const RUNNING = {
  task: 't7', title: 'rename Order to Purchase', state: 'running', standing: 'working',
  text: '5 of 16 · writing invoice.py (212 lines) · $0.61', startedAt: '2026-12-03T22:14:05Z',
  earlierSeconds: 0, spentUsd: 0.61, capUsd: 2, home: { uri: 'file:///p/models/order.py', line: 11 },
  steps: [], question: null, files: [], journal: [],
};

test('a_task_message_is_read_with_what_the_status_bar_needs', () => {
  assert.deepEqual(parseTask(RUNNING), {
    task: 't7', title: 'rename Order to Purchase', state: 'running', standing: 'working',
    text: '5 of 16 · writing invoice.py (212 lines) · $0.61',
    startedAt: Date.parse('2026-12-03T22:14:05Z'), earlierSeconds: 0,
    home: { uri: 'file:///p/models/order.py', line: 11 },
  });
  for (const params of [undefined, null, 'x', {}, { ...RUNNING, startedAt: 'yesterday' }, { ...RUNNING, home: null }]) {
    assert.equal(parseTask(params), undefined);
  }
});

test('the_status_bar_says_the_task_and_ticks_its_clock_from_its_start', () => {
  const task = parseTask(RUNNING)!;
  const at = (seconds: number) => task.startedAt + seconds * 1000;
  assert.equal(taskStatusText(task, at(252)),
    '$(sync~spin) lackey: rename Order to Purchase · 5 of 16 · writing invoice.py (212 lines) · $0.61 · 4m12s');
  assert.equal(taskStatusText(task, at(9.6))?.endsWith(' · 9s'), true);
  // a resumed task counts its earlier runs too
  assert.equal(taskStatusText({ ...task, earlierSeconds: 600 }, at(5))?.endsWith(' · 10m05s'), true);
  // a task waiting on its question shows every run's seconds, standing still
  const waiting = { ...task, state: 'waiting', standing: 'waitingForAnswer', earlierSeconds: 720 };
  assert.equal(taskStatusText(waiting, at(3600))?.endsWith(' · 12m00s'), true);
  // a clock a little behind the server's never says less than nothing
  assert.equal(taskStatusText(task, at(-3))?.endsWith(' · 0s'), true);
});

test('a_task_that_has_ended_has_no_status_text', () => {
  assert.equal(taskStatusText(parseTask({ ...RUNNING, standing: 'ended' })!, Date.now()), undefined);
});
