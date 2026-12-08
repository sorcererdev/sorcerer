import * as assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

// the tests run from out/test/unit: the extension's folder is three up, the workspace three above that
const EXTENSION = join(__dirname, '..', '..', '..');
const manifest = JSON.parse(readFileSync(join(EXTENSION, 'package.json'), 'utf8'));
const { commands, keybindings, menus, views } = manifest.contributes;
const settings: Record<string, { type: string; default: unknown; scope?: string; enum?: string[]; deprecationMessage?: string }> =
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

// every command id the four separate extensions contributed (scry, conjure, spellbook, lackey), as
// their manifests at v0.16.2 list them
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
// ctrl_m_u_is_bound_once); each was bound in an editor only, except the one with its own
// condition (it had none, and now keeps out of the terminal: ctrl_m_reaches_the_shell_in_the_terminal)
const OLD_CHORDS: [string, string[], string?][] = [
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
  ['lackey.task.show', ['ctrl+m l t'], '!terminalFocus'],
];

const UNDO_IDS = ['conjure.keys.undoLast', 'spellbook.undoLast', 'lackey.keys.undoLast'];

// `sorcerer-tools`, not `sorcerer`: the Marketplace keeps a name for one publisher across all of
// them, and `sorcerer` is another publisher's
test('the_extension_is_sorcererdev_sorcerer_tools_of_the_workspace_version', () => {
  assert.equal(manifest.name, 'sorcerer-tools');
  assert.equal(manifest.displayName, 'Sorcerer Tools');
  assert.equal(manifest.publisher, 'sorcererdev');
  assert.equal(manifest.version, workspaceVersion());
  // the lockfile names the version twice; a bump that forgets them leaves `npm ci` the old one
  const lock = JSON.parse(readFileSync(join(EXTENSION, 'package-lock.json'), 'utf8'));
  assert.deepEqual([lock.version, lock.packages[''].version], [workspaceVersion(), workspaceVersion()], 'package-lock.json');
});

test('every_old_command_id_is_still_contributed', () => {
  const contributed = commands.map((c: { command: string }) => c.command);
  // a blocked tool answers its ids under `sorcerer.` (notStartedCommands): no old extension has one
  assert.deepEqual(OLD_COMMAND_IDS.filter(id => id.startsWith('sorcerer.')), []);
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
  for (const [command, keys, when = 'editorTextFocus'] of OLD_CHORDS) {
    assert.deepEqual(bindings(command), keys.map(key => ({ command, key, when })), command);
  }
});

test('ctrl_m_reaches_the_shell_in_the_terminal', () => {
  // with terminal.integrated.allowChords (on by default) a chord that may apply in the terminal
  // takes its first key there, and ctrl+m (Enter) would never reach the shell
  const inTerminal = keybindings.filter((k: { key: string; when?: string }) => k.key.startsWith('ctrl+m ')
    && !(k.when ?? '').includes('editorTextFocus') && !(k.when ?? '').includes('!terminalFocus') && !(k.when ?? '').includes('focusedView')
    && !(k.when ?? '').includes('activeWebviewPanelId'));
  assert.deepEqual(inTerminal, []);
});

test('no_chord_is_bound_twice_in_an_editor', () => {
  const keys = keybindings.filter((k: { when?: string }) => k.when === 'editorTextFocus').map((k: { key: string }) => k.key);
  assert.deepEqual(keys.filter((key: string, i: number) => keys.indexOf(key) !== i), []);
});

// every setting the four separate extensions had, which is read as a fallback (settingOf)
const OLD_SETTINGS = ['scry.path', 'conjure.path', 'spellbook.path', 'spellbook.conjureHoles', 'spellbook.holeSession',
  'spellbook.saveBeforeTest', 'lackey.path'];

test('the_path_settings_are_machine_scoped_and_restricted_under_both_names', () => {
  const paths = ['scry', 'conjure', 'spellbook', 'lackey'].flatMap(tool => [`sorcerer.${tool}.path`, `${tool}.path`]);
  for (const path of paths) assert.equal(settings[path].scope, 'machine', path);
  assert.deepEqual(manifest.capabilities.untrustedWorkspaces.restrictedConfigurations, paths);
});

// readsUnderOldNames is every setting the code reads through settingOf, which falls back to the
// old name, as that old name: `settingOf<boolean>(…, 'spellbook', 'conjureHoles')` is
// `spellbook.conjureHoles`, and a read whose tool is a variable (`binaryOf`'s `tool, 'path'`) is
// the key of all four tools.
function readsUnderOldNames(): string[] {
  const sources = readdirSync(join(EXTENSION, 'src'), { recursive: true, encoding: 'utf8' }).filter(file => file.endsWith('.ts'));
  const reads = sources.flatMap(file => [...readFileSync(join(EXTENSION, 'src', file), 'utf8')
    .matchAll(/(?<![\w])settingOf<[^>]+>\([^,]+,\s*('?)(\w+)\1,\s*'(\w+)'\)/g)]);
  return reads.flatMap(([, quote, tool, key]) => (quote ? [tool] : ['scry', 'conjure', 'spellbook', 'lackey']).map(each => `${each}.${key}`));
}

// settingOf reads an old name, which no manifest declares once its entry is gone: an undeclared
// key has no scope, so a workspace's settings could set it (`"scry.path": "./evil"` would choose
// the program the extension runs). So the old name is read only while the manifest declares it.
test('every_setting_read_under_its_old_name_is_declared_and_a_path_is_restricted', () => {
  const reads = readsUnderOldNames();
  assert.ok(reads.includes('scry.path') && reads.includes('spellbook.conjureHoles'), `the reads are found: ${reads}`);
  for (const old of reads) {
    assert.ok(OLD_SETTINGS.includes(old), `${old} is read under its old name but is not an old setting (read it with newSettingOf)`);
    assert.ok(settings[old], `${old} is declared`);
    if (old.endsWith('.path')) {
      assert.equal(settings[old].scope, 'machine', old);
      assert.ok(manifest.capabilities.untrustedWorkspaces.restrictedConfigurations.includes(old), `${old} is restricted`);
    }
  }
});

test('each_old_setting_is_declared_again_as_deprecated_beside_its_new_name', () => {
  for (const old of OLD_SETTINGS) {
    const now = `sorcerer.${old}`;
    assert.ok(settings[now], `${now} is declared`);
    assert.equal(settings[old].deprecationMessage, `Use ${now}.`, old);
    assert.deepEqual([settings[old].type, settings[old].default, settings[old].scope], [settings[now].type, settings[now].default, settings[now].scope], old);
    assert.equal(settings[now].deprecationMessage, undefined, now);
  }
  const declared = Object.keys(settings).filter(name => !name.startsWith('sorcerer.'));
  assert.deepEqual(declared.sort(), [...OLD_SETTINGS].sort(), 'no other setting outside sorcerer.');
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
  assert.deepEqual([settings['sorcerer.spellbook.saveBeforeTest'].type, settings['sorcerer.spellbook.saveBeforeTest'].default], ['boolean', true]);
  assert.deepEqual([settings['sorcerer.spellbook.conjureHoles'].type, settings['sorcerer.spellbook.conjureHoles'].default], ['boolean', false]);
  assert.deepEqual([settings['sorcerer.spellbook.holeSession'].type, settings['sorcerer.spellbook.holeSession'].default], ['boolean', true]);
});

test('the_task_view_lives_in_the_sorcerer_container', () => {
  assert.equal(views.explorer, undefined);
  assert.deepEqual(manifest.contributes.viewsContainers.activitybar, [{ id: 'sorcerer', title: 'Sorcerer', icon: 'media/sorcerer.svg' }]);
  assert.deepEqual(views.sorcerer.map((view: { id: string }) => view.id), ['sorcerer.spellbookStatus', 'lackey.task']);
  assert.deepEqual(bindings('lackey.task.show'), [{ command: 'lackey.task.show', key: 'ctrl+m l t', when: '!terminalFocus' }]);
  const names = commands.map((c: { command: string }) => c.command);
  for (const wanted of ['show', 'open', 'goToQuestion', 'diff', 'save', 'saveAll', 'journal', 'stop']) {
    assert.ok(names.includes(`lackey.task.${wanted}`), wanted);
  }
  // the commands that need a row are not in the palette
  const hidden = menus.commandPalette.map((m: { command: string }) => m.command);
  assert.deepEqual(hidden.filter((command: string) => command.startsWith('lackey.task.')),
    ['lackey.task.open', 'lackey.task.goToQuestion', 'lackey.task.diff', 'lackey.task.save']);
});

test('scry_draws_its_signs_and_its_text_unless_told_not_to', () => {
  for (const name of ['sorcerer.scry.signs', 'sorcerer.scry.text']) {
    assert.deepEqual([settings[name].type, settings[name].default], ['boolean', true], name);
  }
});

test('the_key_list_is_on_ctrl_m_h_and_ctrl_m_shift_slash_in_an_editor', () => {
  assert.deepEqual(bindings('sorcerer.keys'), [
    { command: 'sorcerer.keys', key: 'ctrl+m shift+/', when: 'editorTextFocus' },
    { command: 'sorcerer.keys', key: 'ctrl+m h', when: 'editorTextFocus' },
  ]);
  assert.equal(commands.find((c: { command: string }) => c.command === 'sorcerer.keys').title, 'Show the keys');
});

test('the_results_keys_act_only_in_the_results_document', () => {
  const only = "resourceScheme == 'spellbook-tests' && editorTextFocus";
  const keys: [string, string][] = [['r', 'spellbook.testAgain'], ['f', 'spellbook.testFailed'], ['x', 'spellbook.stopTests'],
    ['q', 'workbench.action.closeActiveEditor'], ['enter', 'sorcerer.tests.goTo']];
  for (const [key, command] of keys) assert.deepEqual(keybindings.filter((k: { key: string; command: string }) => k.key === key && !k.command.startsWith('sorcerer.status.')), [{ command, key, when: only }], key);
  const contributed = commands.map((c: { command: string }) => c.command);
  for (const [, command] of keys.filter(([, command]) => !command.startsWith('workbench.'))) assert.ok(contributed.includes(command), command);
});

test('the_results_document_has_buttons_in_its_title_bar_for_its_commands', () => {
  const buttons = menus['editor/title'];
  assert.deepEqual(buttons.map((b: { command: string }) => b.command), ['spellbook.testAgain', 'spellbook.testFailed', 'spellbook.stopTests', 'sorcerer.tests.goTo']);
  for (const button of buttons) {
    assert.equal(button.when, "resourceScheme == 'spellbook-tests'", button.command);
    assert.ok(commands.find((c: { command: string }) => c.command === button.command).icon, `${button.command} has an icon`);
  }
});

test('check_the_setup_is_a_command_in_the_palette', () => {
  const command = commands.find((c: { command: string }) => c.command === 'sorcerer.checkSetup');
  assert.deepEqual([command.title, command.category], ['Check the setup', 'sorcerer']);
  assert.ok(!menus.commandPalette.some((m: { command: string }) => m.command === 'sorcerer.checkSetup'));
});

test('ctrl_m_m_and_ctrl_m_b_m_show_the_status_from_anywhere_but_the_terminal', () => {
  assert.deepEqual(bindings('sorcerer.status.show'), ['ctrl+m m', 'ctrl+m b m'].map(key => ({ command: 'sorcerer.status.show', key, when: '!terminalFocus' })));
  assert.ok(commands.some((c: { command: string }) => c.command === 'sorcerer.status.show'));
});

// the keys of the status view, by command
const STATUS_KEYS: [string, string][] = [
  ['sorcerer.status.check', 'r'],
  ['sorcerer.status.switchRoot', 's'],
  ['sorcerer.status.newRoot', 'n'],
  ['sorcerer.status.refresh', 'shift+r'],
];

test('the_status_keys_act_only_in_the_status_view_and_not_in_its_find_box', () => {
  for (const [command, key] of STATUS_KEYS) {
    assert.deepEqual(bindings(command), [{ command, key, when: "focusedView == 'sorcerer.spellbookStatus' && !inputFocus" }], command);
  }
});

test('enter_is_the_trees_own_in_the_status_view', () => {
  // the tree's own Enter selects the focused row and runs its command (sorcerer.status.enter with
  // that row); a key binding would replace it and act on the selection, which the arrows do not move
  assert.deepEqual(bindings('sorcerer.status.enter'), []);
});

test('the_status_view_shows_only_once_spellbook_started', () => {
  // a view with no data provider says "There is no data provider registered…"; spellbook
  // registers the view's provider when it starts, and says so by this context key
  const status = views.sorcerer.find((view: { id: string }) => view.id === 'sorcerer.spellbookStatus');
  assert.equal(status.when, 'sorcerer.spellbook.started');
  const start = readFileSync(join(EXTENSION, 'src', 'spellbook', 'start.ts'), 'utf8');
  assert.match(start, /'setContext', 'sorcerer\.spellbook\.started', true/);
});

test('the_task_view_shows_only_once_lackey_started', () => {
  // as the status view: no "There is no data provider registered…" in a window without lackey
  const task = views.sorcerer.find((view: { id: string }) => view.id === 'lackey.task');
  assert.equal(task.when, 'sorcerer.lackey.started');
  const start = readFileSync(join(EXTENSION, 'src', 'lackey', 'start.ts'), 'utf8');
  assert.match(start, /'setContext', 'sorcerer\.lackey\.started', true/);
});

test('the_status_buttons_sit_where_the_view_draws_them', () => {
  const titled = (command: string) => menus['view/title'].find((m: { command: string }) => m.command === command)?.when;
  assert.equal(titled('sorcerer.status.switchRoot'), 'view == sorcerer.spellbookStatus');
  assert.equal(titled('sorcerer.status.refresh'), 'view == sorcerer.spellbookStatus');
  assert.equal(titled('sorcerer.status.newRoot'), 'view == sorcerer.spellbookStatus && sorcerer.status.canStart');
  const check = menus['view/item/context'].find((m: { command: string }) => m.command === 'sorcerer.status.check');
  assert.deepEqual([check.when, check.group], ['view == sorcerer.spellbookStatus && viewItem == step', 'inline']);
  // the commands that need a row are not in the palette
  const hidden = menus.commandPalette.filter((m: { when: string }) => m.when === 'false').map((m: { command: string }) => m.command);
  assert.ok(hidden.includes('sorcerer.status.enter') && hidden.includes('sorcerer.status.check'));
});

test('ctrl_m_b_n_runs_the_next_step', () => {
  assert.deepEqual(bindings('spellbook.next'), [{ command: 'spellbook.next', key: 'ctrl+m b n', when: 'editorTextFocus' }]);
  assert.equal(commands.find((c: { command: string }) => c.command === 'spellbook.next').title, 'Next step');
});

test('the_generator_window_is_on_by_default_and_ctrl_s_applies_only_in_its_panel', () => {
  const window = settings['sorcerer.spellbook.window'];
  assert.deepEqual([window.type, window.default], ['boolean', true]);
  assert.equal(settings['spellbook.window'], undefined, 'a new setting has no old name');
  assert.deepEqual(bindings('sorcerer.generate.apply'),
    [{ command: 'sorcerer.generate.apply', key: 'ctrl+s', mac: 'cmd+s', when: "activeWebviewPanelId == 'sorcerer.generate'" }]);
  const palette = menus.commandPalette.find((m: { command: string }) => m.command === 'sorcerer.generate.apply');
  assert.equal(palette?.when, "activeWebviewPanelId == 'sorcerer.generate'");
});

test('the_page_script_and_style_are_packaged', () => {
  const ignored = readFileSync(join(EXTENSION, '.vscodeignore'), 'utf8');
  assert.match(ignored, /^!media\/\*\*$/m);
  assert.doesNotMatch(JSON.stringify(manifest.dependencies), /jsdom/, 'jsdom is for the tests only');
});
