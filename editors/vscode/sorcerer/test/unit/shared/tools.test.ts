import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import {
  blockedText, byTool, commandsOf, type Enabled, firstActivationSettings, notStartedCommands, notStartedText, oldExtensionRunning, TOOLS, type Tool,
  toolsToStart,
} from '../../../src/shared/tools';

// every command id the manifest contributes; the tests run from out/test/unit/shared, four below
// the extension's folder
const CONTRIBUTED: string[] = JSON.parse(readFileSync(join(__dirname, '..', '..', '..', '..', 'package.json'), 'utf8'))
  .contributes.commands.map((command: { command: string }) => command.command);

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

test('every_contributed_command_belongs_to_one_tool_or_is_registered_whatever_starts', () => {
  const registeredWhateverStarts = ['sorcerer.undoLast', 'sorcerer.keys', 'sorcerer.checkSetup', 'conjure.keys.undoLast', 'spellbook.undoLast', 'lackey.keys.undoLast'];
  for (const command of CONTRIBUTED) {
    const owners = TOOLS.filter(tool => commandsOf(tool, CONTRIBUTED).includes(command));
    assert.equal(owners.length + (registeredWhateverStarts.includes(command) ? 1 : 0), 1, `${command} belongs to ${owners.join(', ') || 'no tool'}`);
  }
  assert.ok(commandsOf('spellbook', CONTRIBUTED).includes('sorcerer.status.show'), "the status view's commands are spellbook's");
  assert.ok(commandsOf('spellbook', CONTRIBUTED).includes('sorcerer.generate.apply'));
});

test('a_skipped_tool_answers_its_commands_and_a_blocked_one_leaves_them_to_its_old_extension', () => {
  const plan = toolsToStart({ ...all<Enabled>('whenInstalled'), lackey: 'off' }, { ...all(true), scry: false, lackey: false }, { ...all(false), conjure: true });
  assert.deepEqual(plan.map(step => step.start), ['skip', 'blockedByOldExtension', 'run', 'skip']);
  const answered = notStartedCommands(plan, CONTRIBUTED);
  assert.deepEqual(answered.map(stand => stand.command), [...commandsOf('scry', CONTRIBUTED), ...commandsOf('lackey', CONTRIBUTED)]);
  assert.ok(answered.some(stand => stand.tool === 'scry' && stand.command === 'scry.keys.review'));
  assert.ok(!answered.some(stand => stand.command.startsWith('conjure.')), "the old conjure extension owns conjure's ids");
  assert.ok(!answered.some(stand => stand.command === 'lackey.keys.undoLast'), 'ctrl+m u is registered whatever starts');
});

test('a_blocked_tool_answers_only_the_ids_new_in_sorcerer', () => {
  // the old spellbook extension (0.16) registers its manifest's ids and, through its language
  // client, the server's commands (spellbook.next, spellbook.open with a 0.17 server): every one
  // under `spellbook.`. The ids under `sorcerer.` are Sorcerer's own and have no owner.
  const plan = toolsToStart(all<Enabled>('whenInstalled'), all(true), { ...all(false), spellbook: true });
  const answered = notStartedCommands(plan, CONTRIBUTED);
  assert.deepEqual(answered.map(stand => stand.command), commandsOf('spellbook', CONTRIBUTED).filter(command => command.startsWith('sorcerer.')));
  assert.ok(answered.some(stand => stand.command === 'sorcerer.status.show'));
  assert.ok(answered.some(stand => stand.command === 'sorcerer.generate.apply'));
  assert.ok(!answered.some(stand => stand.command.startsWith('spellbook.')), "the old extension's and its server's ids");
  assert.ok(answered.every(stand => stand.start === 'blockedByOldExtension'));
  assert.equal(blockedText('spellbook'),
    'Sorcerer: spellbook does not run here while the old "Spellbook" extension does; uninstall that extension, then reload the window.');
});

test('the_answer_says_why_the_tool_is_not_running_and_how_to_turn_it_on', () => {
  assert.equal(notStartedText('spellbook', 'whenInstalled'),
    'Sorcerer: spellbook is not running because its program was not found; install it, or set sorcerer.spellbook.enabled to "on" to be offered the download, then reload the window.');
  assert.equal(notStartedText('scry', 'off'),
    'Sorcerer: scry is not running because sorcerer.scry.enabled is "off"; set it to "whenInstalled" or "on" and reload the window.');
});
