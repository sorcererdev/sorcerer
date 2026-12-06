import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { Latest, answerOfNewest } from '../../../src/shared/latest';
import { saysNoServer } from '../../../src/spellbook/statusAsks';

test('an_ask_the_view_made_stays_silent_when_no_server_runs', () => {
  assert.equal(saysNoServer('view'), false);
  assert.equal(saysNoServer('person'), true);
});

test('an_answer_overtaken_by_a_save_gives_what_the_save_draws', async () => {
  const latest = new Latest();
  const afterCheck = latest.ask();
  const afterSave = latest.ask();
  assert.equal(await answerOfNewest(latest, afterSave, () => 'status after the save', async () => 'never'), 'status after the save');
  assert.equal(await answerOfNewest(latest, afterCheck, () => 'status after the check', async () => 'status after the save'), 'status after the save');
});

// A check run of steps 1, 2 and 3 with a save in the middle: the save's ask overtakes the run's
// ask after step 1, and the run still goes on to 2 and 3.
test('a_save_in_the_middle_of_a_check_run_does_not_end_the_run', async () => {
  const latest = new Latest();
  let drawn = 'start';
  const ran: number[] = [];
  const ask = async (body: string, overtaken: boolean): Promise<string | undefined> => {
    const ticket = latest.ask();
    if (overtaken) latest.ask();
    const answer = await answerOfNewest(latest, ticket, () => body, async () => drawn);
    if (latest.isNewest(ticket)) drawn = body;
    return answer;
  };
  const run = async (numbers: number[], saveAfter: number): Promise<void> => {
    const [number, ...rest] = numbers;
    if (number === undefined) return;
    ran.push(number);
    const reply = await ask(`after ${number}`, number === saveAfter);
    if (reply !== undefined) await run(rest, saveAfter);
  };
  await run([1, 2, 3], 1);
  assert.deepEqual(ran, [1, 2, 3]);
});
