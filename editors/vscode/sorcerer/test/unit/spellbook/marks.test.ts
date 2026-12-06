import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { holeRanges, ruleLooks } from '../../../src/spellbook/marks';

const range = (line: number, from: number, to: number) => ({ start: { line, character: from }, end: { line, character: to } });

test('only_spellbook_hole_marks_once_each_in_document_order', () => {
  const diagnostics = [
    { source: 'spellbook', code: 'hole', range: range(29, 8, 40) },
    { source: 'spellbook', code: 'commands-use-ports', range: range(4, 0, 14) },
    { source: 'spellbook', code: 'hole', range: range(9, 16, 22) },
    { source: 'scry', code: 'hole', range: range(1, 0, 1) },
    { source: 'spellbook', code: 'hole', range: range(9, 4, 14) },
    { source: 'spellbook', code: 'hole', range: range(9, 4, 14) },
  ];
  assert.deepEqual(holeRanges(diagnostics), [range(9, 4, 14), range(9, 16, 22), range(29, 8, 40)]);
});

test('a_rule_finding_is_a_spellbook_mark_that_is_not_a_hole_with_its_severity', () => {
  const diagnostics = [
    { source: 'spellbook', code: 'hole', severity: 2, range: range(1, 0, 4) },
    { source: 'spellbook', code: 'commands-use-ports', severity: 0, range: range(4, 0, 14) },
    { source: 'spellbook', code: 'naming', severity: 1, range: range(2, 0, 3) },
    { source: 'spellbook', code: 'note', severity: 3, range: range(7, 0, 3) },
    { source: 'conjure', code: 'change', severity: 2, range: range(8, 0, 3) },
  ];
  assert.deepEqual(ruleLooks(diagnostics), [{ line: 2, severity: 'warning' }, { line: 4, severity: 'error' }, { line: 7, severity: 'info' }]);
});

test('a_line_with_several_rule_findings_has_the_most_severe_look', () => {
  const diagnostics = [
    { source: 'spellbook', code: 'a', severity: 1, range: range(4, 0, 1) },
    { source: 'spellbook', code: 'b', severity: 0, range: range(4, 0, 1) },
    { source: 'spellbook', code: 'c', severity: 3, range: range(4, 0, 1) },
  ];
  assert.deepEqual(ruleLooks(diagnostics), [{ line: 4, severity: 'error' }]);
});
