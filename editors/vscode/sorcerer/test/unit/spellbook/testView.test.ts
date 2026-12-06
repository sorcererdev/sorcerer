import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  applyNotification, Coalescer, documentText, EMPTY_RESULTS, foldsOf, fromResults, linkOnLine, linksOf, rangesByRole, type ResultLine,
} from '../../../src/spellbook/testView';

const plain = (text: string, extra: Partial<ResultLine> = {}): ResultLine => ({ text, spans: [], ...extra });

test('started_replaces_the_lines_append_adds_and_ended_replaces_again', () => {
  const started = applyNotification(EMPTY_RESULTS, { run: 1, started: 'running', lines: [plain('a')] });
  assert.deepEqual(started, { run: 1, source: '', latest: { '': 1 }, title: 'running', lines: [plain('a')] });
  const appended = applyNotification(started, { run: 1, append: [plain('b')] });
  assert.deepEqual(appended.lines.map(l => l.text), ['a', 'b']);
  const ended = applyNotification(appended, { run: 1, ended: '2 passed', lines: [plain('c')] });
  assert.deepEqual(ended, { run: 1, source: '', latest: { '': 1 }, title: '2 passed', lines: [plain('c')] });
});

test('a_notification_of_an_older_run_is_ignored', () => {
  const second = applyNotification(EMPTY_RESULTS, { run: 2, started: 'two', lines: [plain('x')] });
  assert.equal(applyNotification(second, { run: 1, append: [plain('late')] }), second);
  assert.equal(applyNotification(second, { run: 1, ended: 'one', lines: [] }), second);
});

test('a_newer_run_starts_over_and_an_append_for_a_run_not_started_is_ignored', () => {
  const first = applyNotification(EMPTY_RESULTS, { run: 1, started: 'one', lines: [plain('x')] });
  assert.equal(applyNotification(first, { run: 2, append: [plain('y')] }), first);
  assert.equal(applyNotification(first, { run: 2, started: 'two', lines: [] }).lines.length, 0);
});

test('the_results_answer_fills_an_empty_document_but_never_replaces_a_run', () => {
  const answer = { title: 'last', lines: [plain('a')] };
  assert.deepEqual(fromResults(EMPTY_RESULTS, answer).lines, [plain('a')]);
  const drawn = applyNotification(EMPTY_RESULTS, { run: 3, started: 'three', lines: [plain('z')] });
  assert.equal(fromResults(drawn, answer), drawn);
});

test('the_key_line_is_drawn', () => {
  const keys = { text: '⏎ go to   r run again', spans: [{ start: 0, end: 1, role: 'key' as const }, { start: 11, end: 12, role: 'key' as const }] };
  assert.equal(documentText([plain('a'), plain('b'), keys]), 'a\nb\n⏎ go to   r run again');
  assert.deepEqual(rangesByRole([plain('a'), keys]).key, [{ line: 1, start: 0, end: 1 }, { line: 1, start: 11, end: 12 }]);
});

test('enter_goes_to_the_link_on_the_cursor_line', () => {
  const lines: ResultLine[] = [plain('title'), { text: '  tests/a.rs:12', spans: [{ start: 2, end: 15, role: 'location' }], target: { uri: 'file:///w/tests/a.rs', line: 11 } }];
  assert.equal(linkOnLine(lines, 0), undefined);
  assert.deepEqual(linkOnLine(lines, 1), { line: 1, start: 2, end: 15, uri: 'file:///w/tests/a.rs', targetLine: 12 });
});

test('spans_become_ranges_by_role_cut_to_the_line', () => {
  const lines: ResultLine[] = [
    { text: 'ok test', spans: [{ start: 0, end: 2, role: 'passed' }, { start: 3, end: 7, role: 'name' }] },
    { text: 'bad', spans: [{ start: 0, end: 99, role: 'failed' }, { start: 2, end: 2, role: 'dim' }] },
  ];
  const ranges = rangesByRole(lines);
  assert.deepEqual(ranges.passed, [{ line: 0, start: 0, end: 2 }]);
  assert.deepEqual(ranges.name, [{ line: 0, start: 3, end: 7 }]);
  assert.deepEqual(ranges.failed, [{ line: 1, start: 0, end: 3 }]);
  assert.deepEqual(ranges.dim, []);
});

test('spans_count_utf16_code_units_as_a_string_does', () => {
  const text = '𝒳 ok';
  assert.equal(text.slice(3, 5), 'ok');
  assert.deepEqual(rangesByRole([{ text, spans: [{ start: 3, end: 5, role: 'passed' }] }]).passed, [{ line: 0, start: 3, end: 5 }]);
});

test('a_line_with_a_target_links_its_location_span_else_the_whole_line_from_line_one', () => {
  const lines: ResultLine[] = [
    { text: '  a.rs:12', spans: [{ start: 2, end: 9, role: 'location' }], target: { uri: 'file:///w/a.rs', line: 11 } },
    { text: 'whole', spans: [], target: { uri: 'file:///w/b.rs', line: 0 } },
    plain('none'),
  ];
  assert.deepEqual(linksOf(lines), [
    { line: 0, start: 2, end: 9, uri: 'file:///w/a.rs', targetLine: 12 },
    { line: 1, start: 0, end: 5, uri: 'file:///w/b.rs', targetLine: 1 },
  ]);
});

test('a_fold_covers_the_next_lines_cut_to_the_document', () => {
  const lines = [plain('a', { fold: 2 }), plain('b'), plain('c'), plain('d', { fold: 5 }), plain('e'), plain('f', { fold: 1 })];
  assert.deepEqual(foldsOf(lines), [{ start: 0, end: 2 }, { start: 3, end: 5 }]);
});

test('another_clients_run_one_is_drawn_after_the_first_clients_run_five', () => {
  const five = applyNotification(EMPTY_RESULTS, { run: 5, started: 'A five', lines: [plain('a')] }, 'A');
  const other = applyNotification(five, { run: 1, started: 'B one', lines: [plain('b')] }, 'B');
  assert.equal(other.title, 'B one');
  assert.deepEqual(applyNotification(other, { run: 1, append: [plain('b2')] }, 'B').lines.map(l => l.text), ['b', 'b2']);
  assert.equal(applyNotification(other, { run: 5, append: [plain('late')] }, 'A').lines.length, 1);
});

test('a_restarted_client_is_a_new_source_and_the_same_clients_stale_run_is_ignored', () => {
  const five = applyNotification(EMPTY_RESULTS, { run: 5, started: 'five', lines: [plain('a')] }, 'c1');
  assert.equal(applyNotification(five, { run: 4, ended: 'four', lines: [] }, 'c1'), five);
  assert.equal(applyNotification(five, { run: 1, started: 'again', lines: [] }, 'c2').title, 'again');
});

test('many_appends_in_one_window_render_once_and_keep_every_line', () => {
  let model = applyNotification(EMPTY_RESULTS, { run: 1, started: 'go', lines: [] }, 'c');
  let renders = 0;
  const seen: number[] = [];
  let tick: (() => void) | undefined;
  const coalescer = new Coalescer<number>(() => { renders++; seen.push(model.lines.length); }, 50, run => { tick = run; return 1; }, () => { tick = undefined; });
  for (let i = 0; i < 20000; i++) {
    model = applyNotification(model, { run: 1, append: [plain(`l${i}`)] }, 'c');
    coalescer.request();
  }
  assert.equal(renders, 0);
  tick?.();
  assert.equal(renders, 1);
  assert.deepEqual(seen, [20000]);
  assert.equal(documentText(model.lines).split('\n').length, 20000);
  coalescer.request();
  coalescer.flush();
  assert.equal(renders, 2);
  coalescer.flush();
  assert.equal(renders, 2);
});
