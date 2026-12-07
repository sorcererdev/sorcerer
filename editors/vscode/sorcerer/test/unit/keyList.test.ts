import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { keyListItems, type Manifest } from '../../src/keyList';

// the tests run from out/test/unit: the extension's folder is three up
const manifest: Manifest = JSON.parse(readFileSync(join(__dirname, '..', '..', '..', 'package.json'), 'utf8'));

const small: Manifest = {
  contributes: {
    commands: [
      { command: 'lackey.keys.do', title: 'Do this' },
      { command: 'scry.keys.why', title: 'Why is this flagged?' },
      { command: 'sorcerer.keys', title: 'Show the keys' },
      { command: 'spellbook.testAgain', title: 'Test again' },
      { command: 'conjure.keys.here', title: 'Conjure' },
    ],
    keybindings: [
      { command: 'lackey.keys.do', key: 'ctrl+m a', when: 'editorTextFocus' },
      { command: 'scry.keys.why', key: 'ctrl+m w', when: 'editorTextFocus' },
      { command: 'scry.keys.why', key: 'ctrl+m s w', when: 'editorTextFocus' },
      { command: 'sorcerer.keys', key: 'ctrl+m h' },
      { command: 'conjure.keys.here', key: 'ctrl+m n', when: 'editorTextFocus' },
      { command: 'spellbook.testAgain', key: 'r', when: "resourceScheme == 'spellbook-tests' && editorTextFocus" },
      { command: 'workbench.action.closeActiveEditor', key: 'q', when: "resourceScheme == 'spellbook-tests' && editorTextFocus" },
    ],
  },
};

test('every_ctrl_m_binding_is_listed_once_with_its_title', () => {
  const items = keyListItems(manifest, 'linux').filter(item => 'command' in item);
  const listed = items.map(item => `${(item as { command: string }).command} ${(item as { label: string }).label}`);
  const bound = manifest.contributes.keybindings.filter(k => k.key.startsWith('ctrl+m ')).map(k => `${k.command} ${k.key}`);
  for (const binding of bound) assert.equal(listed.filter(l => l === binding).length, 1, binding);
  const why = items.find(item => 'label' in item && item.label === 'ctrl+m s w');
  assert.deepEqual(why, { label: 'ctrl+m s w', description: 'Why is this flagged?', command: 'scry.keys.why' });
});

test('groups_come_in_tool_order_with_separators', () => {
  const items = keyListItems(small, 'linux');
  assert.deepEqual(items.map(item => ('separator' in item ? `-- ${item.separator}` : item.label)), [
    '-- general', 'ctrl+m h',
    '-- scry', 'ctrl+m w', 'ctrl+m s w',
    '-- conjure', 'ctrl+m n',
    '-- spellbook', 'r', 'q',
    '-- lackey', 'ctrl+m a',
  ]);
});

test('a_when_limited_key_says_where', () => {
  const items = keyListItems(small, 'linux');
  const again = items.find(item => 'label' in item && item.label === 'r');
  assert.deepEqual(again, { label: 'r', description: 'Test again (in the test results)', command: 'spellbook.testAgain' });
  const close = items.find(item => 'label' in item && item.label === 'q');
  assert.equal((close as { description: string }).description, 'Close active editor (in the test results)');
  const view = keyListItems({ contributes: { commands: [{ command: 'spellbook.status.run', title: 'Run' }],
    keybindings: [{ command: 'spellbook.status.run', key: 'r', when: 'focusedView == spellbook.status' }] } }, 'linux');
  assert.equal((view[1] as { description: string }).description, 'Run (in the status view)');
  const status = keyListItems(manifest, 'linux').filter(item => 'command' in item && item.command.startsWith('sorcerer.status.') && item.label !== 'ctrl+m m' && item.label !== 'ctrl+m b m');
  assert.ok(status.length > 0, 'the status keys are listed');
  for (const item of status) assert.match((item as { description: string }).description, /\(in the status view\)$/, JSON.stringify(item));
});

test('the_generator_windows_apply_key_is_spellbooks_and_says_where', () => {
  const items = keyListItems(manifest, 'linux');
  const apply = items.find(item => 'command' in item && item.command === 'sorcerer.generate.apply');
  assert.deepEqual(apply, { label: 'ctrl+s', description: 'Apply the generator\'s plan (in the generator window)', command: 'sorcerer.generate.apply' });
  const spellbook = items.findIndex(item => 'separator' in item && item.separator === 'spellbook');
  const lackey = items.findIndex(item => 'separator' in item && item.separator === 'lackey');
  const at = items.indexOf(apply!);
  assert.ok(spellbook < at && at < lackey, 'listed under spellbook');
});

test('the_key_list_shows_ctrl_m_b_n_with_its_title', () => {
  const next = keyListItems(manifest, 'linux').find(item => 'label' in item && item.label === 'ctrl+m b n');
  assert.deepEqual(next, { label: 'ctrl+m b n', description: 'Next step', command: 'spellbook.next' });
});

test('the_status_keys_are_spellbooks', () => {
  const items = keyListItems(manifest, 'linux');
  const spellbook = items.findIndex(item => 'separator' in item && item.separator === 'spellbook');
  const lackey = items.findIndex(item => 'separator' in item && item.separator === 'lackey');
  const status = items.filter(item => 'command' in item && item.command.startsWith('sorcerer.status.'));
  assert.ok(status.some(item => 'label' in item && item.label === 'ctrl+m m'), 'ctrl+m m is listed');
  for (const item of status) {
    const at = items.indexOf(item);
    assert.ok(spellbook < at && at < lackey, `${JSON.stringify(item)} is listed under spellbook`);
  }
});

test('a_key_with_its_own_mac_chord_shows_that_one_on_macos', () => {
  const apply = (platform: NodeJS.Platform) =>
    keyListItems(manifest, platform).find(item => 'command' in item && item.command === 'sorcerer.generate.apply');
  assert.equal((apply('darwin') as { label: string }).label, 'cmd+s');
  assert.equal((apply('linux') as { label: string }).label, 'ctrl+s');
  assert.equal((apply('win32') as { label: string }).label, 'ctrl+s');
});

test('a_key_kept_out_of_the_terminal_says_no_place', () => {
  // `!terminalFocus` keeps ctrl+m for the shell; the key works everywhere else
  const shown = keyListItems(manifest, 'linux').find(item => 'label' in item && item.label === 'ctrl+m m');
  assert.deepEqual(shown, { label: 'ctrl+m m', description: 'Show the spellbook status', command: 'sorcerer.status.show' });
});
