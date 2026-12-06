import * as assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

// the tests run from out/test/unit: the extension's folder is three up, the workspace three above that
const EXTENSION = join(__dirname, '..', '..', '..');
const manifest = JSON.parse(readFileSync(join(EXTENSION, 'package.json'), 'utf8'));
const { commands, keybindings, menus, views } = manifest.contributes;
const settings: Record<string, { type: string; default: unknown; scope?: string; enum?: string[] }> =
  Object.assign({}, ...manifest.contributes.configuration.map((section: { properties: object }) => section.properties));

// workspaceVersion is the `version = "…"` line of the workspace's Cargo.toml: the extension
// ships with the release of the same version.
function workspaceVersion(): string {
  const cargo = readFileSync(join(EXTENSION, '..', '..', '..', 'Cargo.toml'), 'utf8');
  const found = /^version\s*=\s*"([^"]+)"/m.exec(cargo);
  assert.ok(found, 'the workspace Cargo.toml names a version');
  return found[1];
}

// the keybindings of a command, as the manifest has them
function bindings(command: string): { command: string; key: string; when?: string }[] {
  return keybindings.filter((k: { command: string }) => k.command === command);
}

// every command id the four separate extensions contributed (scry, conjure, spellbook, lackey)
const OLD_COMMAND_IDS = [
  'scry.keys.why',
  'scry.keys.review',
  'scry.keys.dismiss',
  'scry.keys.list',
  'scry.keys.showCode',
  'conjure.keys.here',
  'conjure.keys.tryHarder',
  'conjure.keys.undo',
  'conjure.keys.showWhy',
  'conjure.keys.undoLast',
  'spellbook.new',
  'spellbook.fixThis',
  'spellbook.fixHere',
  'spellbook.check',
  'spellbook.sync',
  'spellbook.holes',
  'spellbook.undoLast',
  'spellbook.testHere',
  'spellbook.testFile',
  'spellbook.testAll',
  'spellbook.testAgain',
  'spellbook.testFailed',
  'spellbook.stopTests',
  'spellbook.goToTests',
  'spellbook.showTestResults',
  'lackey.keys.do',
  'lackey.keys.goToQuestion',
  'lackey.keys.stop',
  'lackey.keys.showDiff',
  'lackey.keys.undoTask',
  'lackey.keys.journal',
  'lackey.keys.openAnswer',
  'lackey.keys.dismiss',
  'lackey.keys.label',
  'lackey.keys.undoLast',
  'lackey.task.show',
  'lackey.task.open',
  'lackey.task.goToQuestion',
  'lackey.task.diff',
  'lackey.task.save',
  'lackey.task.saveAll',
  'lackey.task.journal',
  'lackey.task.stop',
];

// every chord of the four separate extensions' manifests, by command, except `ctrl+m u` (see
// ctrl_m_u_is_bound_once); each was bound in an editor only, except the ones marked `false`, which
// had no condition
const OLD_CHORDS: [string, string[], boolean?][] = [
  ['scry.keys.why', ['ctrl+m w', 'ctrl+m s w']],
  ['scry.keys.review', ['ctrl+m s r']],
  ['scry.keys.dismiss', ['ctrl+m s x']],
  ['scry.keys.list', ['ctrl+m s l']],
  ['scry.keys.showCode', ['ctrl+m s c']],
  ['conjure.keys.here', ['ctrl+m n', 'ctrl+m c n']],
  ['conjure.keys.tryHarder', ['ctrl+m c t']],
  ['conjure.keys.undo', ['ctrl+m c u']],
  ['conjure.keys.showWhy', ['ctrl+m c w']],
  ['spellbook.new', ['ctrl+m g', 'ctrl+m b g']],
  ['spellbook.fixThis', ['ctrl+m f']],
  ['spellbook.fixHere', ['ctrl+m b f']],
  ['spellbook.check', ['ctrl+m b k']],
  ['spellbook.sync', ['ctrl+m b s']],
  ['spellbook.holes', ['ctrl+m b h']],
  ['spellbook.testHere', ['ctrl+m t', 'ctrl+m b t']],
  ['spellbook.testFile', ['ctrl+m shift+t', 'ctrl+m b shift+t']],
  ['spellbook.goToTests', ['ctrl+m j', 'ctrl+m b j']],
  ['spellbook.showTestResults', ['ctrl+m r', 'ctrl+m b r']],
  ['lackey.keys.do', ['ctrl+m a', 'ctrl+m l a']],
  ['lackey.keys.stop', ['ctrl+m q', 'ctrl+m l q']],
  ['lackey.keys.goToQuestion', ['ctrl+m l r']],
  ['lackey.keys.showDiff', ['ctrl+m l d']],
  ['lackey.keys.undoTask', ['ctrl+m l z']],
  ['lackey.keys.journal', ['ctrl+m l j']],
  ['lackey.keys.openAnswer', ['ctrl+m l o']],
  ['lackey.keys.dismiss', ['ctrl+m l x']],
  ['lackey.keys.label', ['ctrl+m l l']],
  ['lackey.task.show', ['ctrl+m l t'], false],
];

const UNDO_IDS = ['conjure.keys.undoLast', 'spellbook.undoLast', 'lackey.keys.undoLast'];

test('the_extension_is_sorcererdev_sorcerer_of_the_workspace_version', () => {
  assert.equal(manifest.name, 'sorcerer');
  assert.equal(manifest.publisher, 'sorcererdev');
  assert.equal(manifest.version, workspaceVersion());
});

test('every_old_command_id_is_still_contributed', () => {
  const contributed = commands.map((c: { command: string }) => c.command);
  for (const id of OLD_COMMAND_IDS) assert.ok(contributed.includes(id), id);
  assert.equal(new Set(contributed).size, contributed.length, 'no id is contributed twice');
});

test('ctrl_m_u_is_bound_once', () => {
  assert.deepEqual(keybindings.filter((k: { key: string }) => k.key === 'ctrl+m u'),
    [{ command: 'sorcerer.undoLast', key: 'ctrl+m u', when: 'editorTextFocus' }]);
  const hidden = menus.commandPalette.filter((m: { when: string }) => m.when === 'false').map((m: { command: string }) => m.command);
  for (const id of UNDO_IDS) {
    assert.ok(hidden.includes(id), `${id} is hidden from the palette`);
    assert.deepEqual(bindings(id), [], id);
  }
});

test('every_chord_of_the_four_old_manifests_is_bound_to_the_same_command', () => {
  for (const [command, keys, inEditorOnly = true] of OLD_CHORDS) {
    assert.deepEqual(bindings(command), keys.map(key => (inEditorOnly ? { command, key, when: 'editorTextFocus' } : { command, key })), command);
  }
});

test('no_chord_is_bound_twice_in_an_editor', () => {
  const keys = keybindings.filter((k: { when?: string }) => k.when === 'editorTextFocus').map((k: { key: string }) => k.key);
  assert.deepEqual(keys.filter((key: string, i: number) => keys.indexOf(key) !== i), []);
});

test('the_path_settings_are_machine_scoped_and_restricted', () => {
  const paths = ['scry.path', 'conjure.path', 'spellbook.path', 'lackey.path'];
  for (const path of paths) assert.equal(settings[path].scope, 'machine', path);
  assert.deepEqual(manifest.capabilities.untrustedWorkspaces.restrictedConfigurations, paths);
});

test('each_tool_is_switched_by_a_setting_that_starts_it_when_installed', () => {
  for (const tool of ['scry', 'conjure', 'spellbook', 'lackey']) {
    const setting = settings[`sorcerer.${tool}.enabled`];
    assert.deepEqual(setting.enum, ['whenInstalled', 'on', 'off'], tool);
    assert.equal(setting.default, 'whenInstalled', tool);
  }
});

test('the_commands_of_each_tool_are_in_its_category_with_plain_titles', () => {
  for (const c of commands.filter((c: { command: string }) => c.command !== 'sorcerer.undoLast')) {
    const tool = c.command.split('.')[0];
    assert.equal(c.category, tool, c.command);
    assert.doesNotMatch(c.title, new RegExp(`sorcerer|${tool}:`, 'i'), c.command);
  }
  assert.equal(commands.find((c: { command: string }) => c.command === 'spellbook.new').title, 'Generate…');
});

test('the_spellbook_test_commands_do_not_reuse_the_servers_command_ids', () => {
  const servers = ['spellbook.test', 'spellbook.testStop', 'spellbook.testResults', 'spellbook.testsFor'];
  for (const c of commands) assert.ok(!servers.includes(c.command), c.command);
});

test('spellbooks_settings_have_their_defaults', () => {
  assert.deepEqual([settings['spellbook.saveBeforeTest'].type, settings['spellbook.saveBeforeTest'].default], ['boolean', true]);
  assert.deepEqual([settings['spellbook.conjureHoles'].type, settings['spellbook.conjureHoles'].default], ['boolean', false]);
  assert.deepEqual([settings['spellbook.holeSession'].type, settings['spellbook.holeSession'].default], ['boolean', true]);
});

test('the_task_view_is_in_the_explorer_and_ctrl_m_l_t_and_the_status_bar_reveal_it', () => {
  assert.deepEqual(views.explorer.map((view: { id: string }) => view.id), ['lackey.task']);
  assert.deepEqual(bindings('lackey.task.show'), [{ command: 'lackey.task.show', key: 'ctrl+m l t' }]);
  const names = commands.map((c: { command: string }) => c.command);
  for (const wanted of ['show', 'open', 'goToQuestion', 'diff', 'save', 'saveAll', 'journal', 'stop']) {
    assert.ok(names.includes(`lackey.task.${wanted}`), wanted);
  }
  // the commands that need a row are not in the palette
  const hidden = menus.commandPalette.map((m: { command: string }) => m.command);
  assert.deepEqual(hidden.filter((command: string) => command.startsWith('lackey.task.')),
    ['lackey.task.open', 'lackey.task.goToQuestion', 'lackey.task.diff', 'lackey.task.save']);
});
