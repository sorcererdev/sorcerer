import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { firstSentence, looksOf } from '../../../src/scry/looks';

// the tests run from out/test/unit/scry: the extension's folder is four up
const CASES = join(__dirname, '..', '..', '..', '..', 'test', 'fixtures', 'first_sentence.json');

const finding = (line: number, code: string, message = 'f adds two.', source = 'scry') => ({ source, code, message, line });

test('first_sentence_matches_every_shared_case', () => {
  const cases: { message: string; width: number; expected: string }[] = JSON.parse(readFileSync(CASES, 'utf8'));
  assert.ok(cases.length > 0);
  for (const { message, width, expected } of cases) assert.equal(firstSentence(message, width), expected, JSON.stringify(message));
});

test('each_code_gets_its_type_and_stale_forms_are_stale', () => {
  const looks = looksOf([
    finding(0, 'bug'), finding(1, 'assumption'), finding(2, 'convention'), finding(3, 'design'),
    finding(4, 'bug-stale'), finding(5, 'design-stale'),
  ], 60);
  assert.deepEqual(looks.map(l => [l.line, l.type, l.stale]), [
    [0, 'bug', false], [1, 'assumption', false], [2, 'convention', false], [3, 'design', false],
    [4, 'bug', true], [5, 'design', true],
  ]);
});

test('the_text_is_the_types_glyph_and_the_first_sentence', () => {
  const looks = looksOf([
    finding(1, 'bug', 'f adds two, not one. The caller expects one.\nrule: r1'),
    finding(2, 'assumption', 'g assumes y is set.'),
    finding(3, 'convention', 'Use the clock.'),
    finding(4, 'design', 'Split this.'),
    finding(5, 'naming', 'Rename it.'),
  ], 60);
  assert.deepEqual(looks.map(l => l.text), ['! f adds two, not one.', '? g assumes y is set.', '§ Use the clock.', '~ Split this.', '• Rename it.']);
});

test('an_unknown_code_is_other', () => {
  assert.deepEqual(looksOf([finding(1, 'naming'), finding(2, 'naming-stale')], 60).map(l => [l.type, l.stale]), [['other', false], ['other', true]]);
});

test('two_findings_on_a_line_give_one_look', () => {
  const looks = looksOf([finding(1, 'convention', 'Use the clock.'), finding(1, 'bug', 'It breaks.'), finding(0, 'bug')], 60);
  assert.deepEqual(looks.map(l => [l.line, l.type]), [[0, 'bug'], [1, 'convention']]);
});

test('other_sources_are_left_out', () => {
  assert.deepEqual(looksOf([finding(1, 'bug', 'x', 'rust-analyzer'), finding(2, 'r1', 'x', 'spellbook'), { code: 'bug', message: 'x', line: 3 }], 60), []);
});
