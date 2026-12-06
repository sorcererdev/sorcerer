import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { byTool, type Enabled, firstActivationSettings, oldExtensionRunning, type Tool, toolsToStart } from '../../../src/shared/tools';

const all = <T>(value: T): Record<Tool, T> => ({ scry: value, conjure: value, spellbook: value, lackey: value });

// how the one tool scry starts, the other three off and found nowhere
function scryStarts(enabled: Enabled, binaryFound: boolean, oldRunning = false): string {
  const plan = toolsToStart({ ...all<Enabled>('off'), scry: enabled }, { ...all(false), scry: binaryFound }, { ...all(false), scry: oldRunning });
  return plan.find(step => step.tool === 'scry')!.start;
}

test('when_installed_runs_a_found_binary_and_is_silent_without_one', () => {
  assert.equal(scryStarts('whenInstalled', true), 'run');
  assert.equal(scryStarts('whenInstalled', false), 'skip');
});

test('on_runs_a_found_binary_and_offers_the_download_without_one', () => {
  assert.equal(scryStarts('on', true), 'run');
  assert.equal(scryStarts('on', false), 'offerDownload');
});

test('off_starts_nothing_whatever_is_found', () => {
  assert.equal(scryStarts('off', true), 'skip');
  assert.equal(scryStarts('off', false), 'skip');
});

test('an_old_extension_still_running_blocks_its_tool_whatever_enabled_says', () => {
  for (const enabled of ['whenInstalled', 'on', 'off'] as const) {
    assert.equal(scryStarts(enabled, true, true), 'blockedByOldExtension');
    assert.equal(scryStarts(enabled, false, true), 'blockedByOldExtension');
  }
});

test('the_tools_start_in_order_and_a_blocked_one_leaves_the_others_running', () => {
  const plan = toolsToStart(all<Enabled>('whenInstalled'), all(true), { ...all(false), scry: true });
  assert.deepEqual(plan, [
    { tool: 'scry', start: 'blockedByOldExtension' },
    { tool: 'conjure', start: 'run' },
    { tool: 'spellbook', start: 'run' },
    { tool: 'lackey', start: 'run' },
  ]);
});

test('an_old_extension_runs_only_when_it_is_there_and_has_a_main', () => {
  assert.equal(oldExtensionRunning(undefined), false);
  assert.equal(oldExtensionRunning({ packageJSON: {} }), false, 'a retired stub has no main');
  assert.equal(oldExtensionRunning({ packageJSON: { main: './dist/extension.js' } }), true);
});

test('the_first_activation_turns_on_each_tool_whose_old_extension_is_installed', () => {
  assert.deepEqual(firstActivationSettings({ scry: true, conjure: false, spellbook: true, lackey: false }), { scry: 'on', spellbook: 'on' });
  assert.deepEqual(firstActivationSettings(all(false)), {});
});

test('by_tool_makes_one_value_for_each_tool', () => {
  assert.deepEqual(byTool(tool => tool.length), { scry: 4, conjure: 7, spellbook: 9, lackey: 6 });
});
