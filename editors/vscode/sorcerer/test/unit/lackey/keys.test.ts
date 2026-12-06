import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { actionsFor, KEYS, keysByName, needsPick, actionToRun } from '../../../src/lackey/keys';

const LINE = [
  { title: 'lackey: do this · ~$0.50 · sonnet' },
  { title: 'lackey: Dismiss' },
  { title: 'lackey: this was a question' },
  { title: 'lackey: this was a claim' },
  { title: 'lackey: this was an instruction' },
  { title: 'lackey: this was nothing' },
];

function key(command: string) {
  const found = KEYS.find(k => k.command === command);
  assert.ok(found, command);
  return found;
}

test('do_this_runs_the_offer_whatever_its_price', () => {
  assert.deepEqual(actionsFor(LINE, key('lackey.keys.do')), [LINE[0]]);
});

test('an_exact_key_runs_only_the_action_of_that_title', () => {
  assert.deepEqual(actionsFor(LINE, key('lackey.keys.dismiss')), [LINE[1]]);
  assert.deepEqual(actionsFor(LINE, key('lackey.keys.undoTask')), []);
});

test('the_label_key_offers_the_four_labels_to_choose_from', () => {
  const label = key('lackey.keys.label');
  assert.equal(label.choose, true);
  assert.deepEqual(actionsFor(LINE, label).map(a => a.title), LINE.slice(2).map(a => a.title));
});

test('the_keys_are_neovims_letters_under_ctrl_m', () => {
  assert.deepEqual(KEYS.flatMap(k => k.keys), ['ctrl+m a', 'ctrl+m l a', 'ctrl+m l r', 'ctrl+m q', 'ctrl+m l q', 'ctrl+m l d', 'ctrl+m l z', 'ctrl+m l j', 'ctrl+m l o', 'ctrl+m l x', 'ctrl+m l l']);
});

test('the_server_is_told_the_answer_chords_by_name', () => {
  assert.deepEqual(keysByName(KEYS), { sendAnswer: 'ctrl+m a', goToQuestion: 'ctrl+m l r', openAnswer: 'ctrl+m l o' });
});

test('do_this_also_sends_the_answer_where_the_line_offers_it', () => {
  const answer = [{ title: 'lackey: send this answer' }, { title: 'lackey: Dismiss' }];
  assert.deepEqual(actionsFor(answer, key('lackey.keys.do')), [answer[0]]);
});

test('go_to_the_question_runs_only_that_action', () => {
  const line = [{ title: "lackey: Go to lackey's question" }, { title: 'lackey: send this answer' }];
  assert.deepEqual(actionsFor(line, key('lackey.keys.goToQuestion')), [line[0]]);
});

test('do_this_also_sends_text_jev_took_for_the_answer_to_the_open_question', () => {
  const line = [
    { title: 'lackey: send this as your answer to “Rename the table too?”' },
    { title: 'lackey: this was nothing' },
  ];
  assert.deepEqual(actionsFor(line, key('lackey.keys.do')), [line[0]]);
});

test('do_this_matches_both_offers_of_an_instruction_that_may_continue_a_task', () => {
  const line = [
    { title: 'lackey: do this · continues “refuse late cancellations”' },
    { title: 'lackey: do this as a new task · ~$0.50 · sonnet' },
    { title: 'lackey: Dismiss' },
  ];
  assert.deepEqual(actionsFor(line, key('lackey.keys.do')), line.slice(0, 2));
});

test('do_this_asks_which_when_the_line_offers_a_resume_and_a_new_task', () => {
  const line = [
    { title: 'lackey: do this · continues “Add median”' },
    { title: 'lackey: do this as a new task · ~$0.50 · sonnet' },
    { title: 'lackey: Dismiss' },
  ];
  const matching = actionsFor(line, key('lackey.keys.do'));
  assert.deepEqual(matching, [line[0], line[1]]);
  assert.equal(needsPick(matching, key('lackey.keys.do')), true);
});

test('do_this_runs_a_single_offer_without_asking', () => {
  const matching = actionsFor(LINE, key('lackey.keys.do'));
  assert.equal(needsPick(matching, key('lackey.keys.do')), false);
});

test('a_key_that_does_not_choose_never_asks', () => {
  assert.equal(needsPick([{}, {}], key('lackey.keys.dismiss')), false);
});

test('choosing_an_item_of_the_quick_pick_runs_that_offer', async () => {
  const offers = [{ title: 'lackey: do this · continues “x”' }, { title: 'lackey: do this as a new task' }];
  const run = await actionToRun(offers, key('lackey.keys.do'), async actions => actions[1]);
  assert.equal(run, offers[1]);
});

test('cancelling_the_quick_pick_runs_nothing', async () => {
  const offers = [{ title: 'lackey: do this · continues “x”' }, { title: 'lackey: do this as a new task' }];
  assert.equal(await actionToRun(offers, key('lackey.keys.do'), async () => undefined), undefined);
});

test('a_single_offer_runs_without_the_quick_pick_being_shown', async () => {
  const offer = { title: 'lackey: do this · ~$0.50' };
  const pick = async () => { throw new Error('asked'); };
  assert.equal(await actionToRun([offer], key('lackey.keys.do'), pick), offer);
});
