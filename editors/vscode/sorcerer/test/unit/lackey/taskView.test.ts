import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { parseTaskView, taskTree, type TaskView } from '../../../src/lackey/taskView';

const MESSAGE = {
  task: 't7', title: 'rename Order to Purchase', state: 'running', standing: 'working',
  text: '5 of 16 · writing billing/invoice.py (212 lines) · $0.61', startedAt: '2026-12-03T22:14:05Z',
  earlierSeconds: 0, spentUsd: 0.61, capUsd: 2, home: { uri: 'file:///p/models/order.py', line: 11 },
  steps: [
    { text: 'models/order.py', state: 'done' },
    { text: 'billing/invoice.py', state: 'doing' },
    { text: 'billing/refund.py', state: 'waiting' },
  ],
  question: null,
  files: [
    { uri: 'file:///p/models/order.py', relative: 'models/order.py', line: 12, added: 12, taken: 12, saved: 'unsaved', new: false },
    { uri: 'file:///p/billing/invoice.py', relative: 'billing/invoice.py', line: 3, added: 8, taken: 8, saved: 'saved', new: false },
    { uri: 'file:///p/billing/new.py', relative: 'billing/new.py', line: 0, added: 4, taken: 0, saved: 'closedUnsaved', new: true },
  ],
  journal: [
    { seconds: 242, kind: 'said', text: 'Now the billing package:\nfour files import Order.' },
    { seconds: 248, kind: 'tool', text: 'writing billing/invoice.py' },
  ],
};

function view(change: Record<string, unknown> = {}): TaskView {
  const parsed = parseTaskView({ ...MESSAGE, ...change });
  assert.ok(parsed);
  return parsed;
}

const at = (task: TaskView, seconds: number) => task.startedAt + seconds * 1000;

test('a_task_message_is_read_whole_and_a_task_without_its_parts_is_none', () => {
  const task = view();
  assert.equal(task.steps.length, 3);
  assert.equal(task.files[2].saved, 'closedUnsaved');
  assert.equal(task.journal[1].seconds, 248);
  assert.equal(task.spentUsd, 0.61);
  assert.equal(parseTaskView({ ...MESSAGE, startedAt: 'yesterday' }), undefined);
  // lists a server left out are empty
  const bare = parseTaskView({ ...MESSAGE, steps: undefined, files: undefined, journal: undefined, question: undefined });
  assert.deepEqual([bare?.steps, bare?.files, bare?.journal, bare?.question], [[], [], [], undefined]);
});

test('the_tree_has_the_header_then_steps_question_files_and_journal', () => {
  const tree = taskTree(view(), at(view(), 252));
  assert.deepEqual(tree.map(node => node.kind), ['header', 'steps', 'question', 'files', 'journal']);
  assert.equal(tree[0].label, 'rename Order to Purchase');
  assert.equal(tree[0].description, 'running · 4m12s · $0.61 of $2.00');
  assert.equal(tree[0].tooltip, '5 of 16 · writing billing/invoice.py (212 lines) · $0.61');
});

test('the_header_says_a_spend_counted_high', () => {
  const countedHigh = view({ pricing: 'unknownCountedHigh' });
  assert.equal(taskTree(countedHigh, at(countedHigh, 252))[0].description,
    'running · 4m12s · $0.61 of $2.00 (price unknown, counted high)');
  assert.equal(view().pricing, 'known');
});

test('the_header_says_what_a_waiting_task_waits_for_and_stands_still', () => {
  const waiting = view({ state: 'waiting', standing: 'waitingForAnswer', earlierSeconds: 720 });
  assert.equal(taskTree(waiting, at(waiting, 3600))[0].description, 'waiting for your answer · 12m00s · $0.61 of $2.00');
  const permission = view({ standing: 'waitingForPermission' });
  assert.match(taskTree(permission, at(permission, 5))[0].description ?? '', /^waiting for you · 5s/);
  const done = view({ state: 'done', standing: 'ended', earlierSeconds: 300 });
  assert.equal(taskTree(done, at(done, 99))[0].description, 'done · 5m00s · $0.61 of $2.00');
});

test('the_steps_are_all_there_with_their_state_and_the_count', () => {
  const steps = taskTree(view(), 0)[1];
  assert.equal(steps.label, 'Steps');
  assert.equal(steps.description, '1 of 3');
  assert.deepEqual(steps.children.map(step => [step.label, step.icon]),
    [['models/order.py', 'check'], ['billing/invoice.py', 'sync~spin'], ['billing/refund.py', 'circle-outline']]);
  assert.equal(steps.open, 'expanded');
});

test('a_task_without_a_step_list_says_so_with_its_files', () => {
  const steps = taskTree(view({ steps: [] }), 0)[1];
  assert.equal(steps.description, 'no list kept · 3 files');
  assert.deepEqual(steps.children, []);
  assert.equal(steps.open, 'none');
});

test('a_hundred_waiting_steps_are_not_folded_by_us', () => {
  const many = Array.from({ length: 100 }, (_, i) => ({ text: `step ${i}`, state: 'waiting' }));
  assert.equal(taskTree(view({ steps: many }), 0)[1].children.length, 100);
});

test('the_question_is_none_or_its_first_line_and_where_it_is', () => {
  assert.equal(taskTree(view(), 0)[2].description, '(none)');
  assert.equal(taskTree(view(), 0)[2].open, 'none');
  const asked = taskTree(view({ question: { text: 'Refuse at two hours?\nOr at one?', uri: 'file:///p/models/order.py', line: 11, inNote: false } }), 0)[2];
  assert.equal(asked.children.length, 1);
  assert.equal(asked.children[0].label, 'Refuse at two hours?');
  assert.equal(asked.children[0].description, 'in models/order.py:12');
  assert.deepEqual(asked.children[0].at, { uri: 'file:///p/models/order.py', line: 11 });
  const inNote = taskTree(view({ question: { text: 'Why?', uri: 'file:///p/notes/n.md', line: 4, inNote: true } }), 0)[2];
  assert.equal(inNote.children[0].description, "in the task's note");
});

test('the_files_say_what_is_not_saved_and_what_is_lost', () => {
  const files = taskTree(view(), 0)[3];
  assert.equal(files.label, 'Files');
  assert.equal(files.description, '3 touched · 1 not saved');
  assert.deepEqual(files.children.map(file => [file.label, file.description, file.context]), [
    ['models/order.py', '+12 −12 · not saved', 'unsaved'],
    ['billing/invoice.py', '+8 −8', 'saved'],
    ['billing/new.py', "+4 −0 · new · closed unsaved: the task's change is lost, there is nothing to save", 'lost'],
  ]);
  assert.deepEqual(files.children[0].file, { uri: 'file:///p/models/order.py', line: 12 });
});

test('the_whole_journal_is_there_collapsed_with_each_entry_on_one_line', () => {
  const journal = taskTree(view(), 0)[4];
  assert.equal(journal.label, 'Journal');
  assert.equal(journal.open, 'collapsed');
  assert.deepEqual(journal.children.map(entry => entry.label), [
    '4m02s  said: Now the billing package: four files import Order.',
    '4m08s  writing billing/invoice.py',
  ]);
  assert.equal(journal.children[0].tooltip, 'Now the billing package:\nfour files import Order.');
  const many = Array.from({ length: 500 }, (_, i) => ({ seconds: i, kind: 'tool', text: `tool ${i}` }));
  assert.equal(taskTree(view({ journal: many }), 0)[4].children.length, 500);
  const none = taskTree(view({ journal: [] }), 0)[4];
  assert.equal(none.description, '(nothing yet)');
  assert.equal(none.open, 'none');
});

test('every_node_has_an_id_that_is_the_same_on_the_next_redraw', () => {
  const ids = (task: TaskView) => JSON.stringify(taskTree(task, 0, ).flatMap(function walk(node): string[] { return [node.id, ...node.children.flatMap(walk)]; }));
  assert.equal(ids(view()), ids(view({ text: 'another sentence' })));
});
