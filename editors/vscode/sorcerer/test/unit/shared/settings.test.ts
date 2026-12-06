import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { newSettingOf, type SettingsReader, settingOf } from '../../../src/shared/settings';

type Levels = { globalValue?: unknown; workspaceValue?: unknown; workspaceFolderValue?: unknown };

// a stand-in for VS Code's configuration: each setting's values by level, as `inspect` gives them
function reader(settings: Record<string, Levels>): SettingsReader {
  return { inspect: <T>(section: string) => settings[section] as { globalValue?: T; workspaceValue?: T; workspaceFolderValue?: T } | undefined };
}

test('an_old_name_in_user_settings_is_used_while_the_new_name_is_unset', () => {
  assert.equal(settingOf(reader({ 'scry.path': { globalValue: '/opt/scry' } }), 'scry', 'path'), '/opt/scry');
  assert.equal(settingOf(reader({ 'spellbook.holeSession': { workspaceValue: false } }), 'spellbook', 'holeSession'), false);
});

test('the_new_name_wins_at_every_level_where_it_is_set', () => {
  const levels = ['globalValue', 'workspaceValue', 'workspaceFolderValue'] as const;
  for (const newLevel of levels) {
    for (const oldLevel of levels) {
      const settings = reader({ 'sorcerer.scry.path': { [newLevel]: '/new/scry' }, 'scry.path': { [oldLevel]: '/old/scry' } });
      assert.equal(settingOf(settings, 'scry', 'path'), '/new/scry', `new at ${newLevel}, old at ${oldLevel}`);
    }
  }
});

test('the_most_specific_level_of_a_name_wins', () => {
  const settings = reader({ 'sorcerer.spellbook.saveBeforeTest': { globalValue: true, workspaceValue: false } });
  assert.equal(settingOf(settings, 'spellbook', 'saveBeforeTest'), false);
  const folder = reader({ 'sorcerer.spellbook.saveBeforeTest': { globalValue: true, workspaceValue: false, workspaceFolderValue: true } });
  assert.equal(settingOf(folder, 'spellbook', 'saveBeforeTest'), true);
});

test('both_names_unset_give_undefined', () => {
  assert.equal(settingOf(reader({}), 'scry', 'path'), undefined);
  assert.equal(settingOf(reader({ 'scry.path': {} }), 'scry', 'path'), undefined);
});

test('a_setting_with_no_old_name_is_read_under_its_new_name_only', () => {
  const settings = reader({ 'scry.enabled': { globalValue: 'off' } });
  assert.equal(newSettingOf(settings, 'scry', 'enabled'), undefined);
  assert.equal(newSettingOf(reader({ 'sorcerer.scry.enabled': { workspaceValue: 'on' } }), 'scry', 'enabled'), 'on');
});
